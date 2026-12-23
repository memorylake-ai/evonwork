// Local artifact renderer. No file URL, persistent web storage, native JS
// bridge, desktop capture or foreground application access is required.
#import <AppKit/AppKit.h>
#import <WebKit/WebKit.h>

@interface Preview : NSObject <WKNavigationDelegate>
@property(nonatomic) BOOL loading;
@property(nonatomic) BOOL failed;
@property(nonatomic) BOOL initial;
@end
@implementation Preview
- (void)webView:(WKWebView *)view decidePolicyForNavigationAction:(WKNavigationAction *)action
    decisionHandler:(void (^)(WKNavigationActionPolicy))decision {
  BOOL allow = self.initial && action.targetFrame.mainFrame &&
               [action.request.URL.absoluteString isEqual:@"about:blank"];
  if (allow) self.initial = NO;
  decision(allow ? WKNavigationActionPolicyAllow : WKNavigationActionPolicyCancel);
}
- (void)webView:(WKWebView *)view didFinishNavigation:(WKNavigation *)nav { self.loading = NO; }
- (void)webView:(WKWebView *)view didFailNavigation:(WKNavigation *)nav withError:(NSError *)error { self.failed = YES; }
- (void)webView:(WKWebView *)view didFailProvisionalNavigation:(WKNavigation *)nav withError:(NSError *)error { self.failed = YES; }
- (void)webViewWebContentProcessDidTerminate:(WKWebView *)view { self.failed = YES; }
@end

static void pumpUntil(BOOL (^done)(void), double seconds) {
  NSDate *end = [NSDate dateWithTimeIntervalSinceNow:seconds];
  while (!done() && end.timeIntervalSinceNow > 0)
    [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.015]];
}

static NSDictionary *run(WKWebView *view, Preview *policy, NSDictionary *request, NSString *probe) {
  if (request[@"html"]) {
    policy.loading = policy.initial = YES;
    [view loadHTMLString:request[@"html"] baseURL:nil];
    pumpUntil(^BOOL { return !policy.loading || policy.failed; }, 10);
  }
  if (policy.loading || policy.failed) return @{@"error":@"Unable to render this HTML. Reopen the file."};
  __block BOOL done = NO;
  __block NSMutableDictionary *result;
  [view callAsyncJavaScript:probe arguments:@{@"command":request[@"command"]}
    inFrame:nil inContentWorld:WKContentWorld.defaultClientWorld completionHandler:^(id value, NSError *error) {
      if (!error && [value isKindOfClass:NSDictionary.class]) result = [value mutableCopy];
      done = YES;
    }];
  pumpUntil(^BOOL { return done; }, 6);
  if (!result) return @{@"error":@"Page did not respond. Reopen the file."};
  if ([request[@"command"][@"action"] isEqual:@"browser_screenshot"]) {
    __block BOOL captured = NO;
    WKSnapshotConfiguration *shot = [WKSnapshotConfiguration new];
    shot.snapshotWidth = @(view.bounds.size.width);
    [view takeSnapshotWithConfiguration:shot completionHandler:^(NSImage *image,NSError *error) {
      if (image && !error) {
        NSBitmapImageRep *pixels = [NSBitmapImageRep imageRepWithData:image.TIFFRepresentation];
        // A text-only model also needs a signal from the actual bitmap.
        // Report uniform samples without treating a sparse chart as a failure.
        NSColor *first = [pixels colorAtX:0 y:0];
        BOOL uniform = YES;
        for (NSInteger y = 0; y < pixels.pixelsHigh && uniform; y += 4) {
          for (NSInteger x = 0; x < pixels.pixelsWide; x += 4) {
            if (![first isEqual:[pixels colorAtX:x y:y]]) { uniform = NO; break; }
          }
        }
        result[@"text"] = [NSString stringWithFormat:@"Screenshot %ldx%ld pixels, %@.\n%@",
          (long)pixels.pixelsWide, (long)pixels.pixelsHigh,
          uniform ? @"one sampled color (check for a blank page)" : @"multiple sampled colors",
          result[@"text"]];
        NSData *png = [pixels representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
        result[@"png"] = [png base64EncodedStringWithOptions:0];
      }
      captured = YES;
    }];
    pumpUntil(^BOOL { return captured; }, 6);
    if (!result[@"png"]) return @{@"error":@"Could not capture the preview."};
  }
  return result;
}

int main(int argc, const char **argv) {
  @autoreleasepool {
    [NSApplication sharedApplication];
    [NSApp setActivationPolicy:NSApplicationActivationPolicyProhibited];
    NSString *path = [NSBundle.mainBundle.executablePath.stringByDeletingLastPathComponent
                      stringByAppendingPathComponent:@"../probe.js"];
    NSString *probe = [NSString stringWithContentsOfFile:path encoding:NSUTF8StringEncoding error:NULL];
    if (!probe) return 2;
    probe = [probe stringByAppendingString:@"\nreturn await inspectPreview(command);"];
    WKWebViewConfiguration *config = [WKWebViewConfiguration new];
    config.websiteDataStore = WKWebsiteDataStore.nonPersistentDataStore;
    config.preferences.javaScriptCanOpenWindowsAutomatically = NO;
    config.preferences.inactiveSchedulingPolicy = WKInactiveSchedulingPolicyNone;
    config.mediaTypesRequiringUserActionForPlayback = WKAudiovisualMediaTypeAll;
    NSRect rect = NSMakeRect(0,0,1024,720);
    NSWindow *window = [[NSWindow alloc] initWithContentRect:rect styleMask:NSWindowStyleMaskBorderless
                               backing:NSBackingStoreBuffered defer:NO];
    WKWebView *view = [[WKWebView alloc] initWithFrame:rect configuration:config];
    window.contentView = view;
    window.ignoresMouseEvents = YES;
    window.alphaValue = 0;
    Preview *policy = [Preview new];
    view.navigationDelegate = policy;
    char *line = NULL;
    size_t cap = 0;
    ssize_t length;
    while ((length = getline(&line, &cap, stdin)) > 0) {
      @autoreleasepool {
        NSDictionary *request = [NSJSONSerialization JSONObjectWithData:[NSData dataWithBytes:line length:length]
                                     options:0 error:NULL];
        if (!request) return 3;
        NSDictionary *response = run(view, policy, request, probe);
        NSData *json = [NSJSONSerialization dataWithJSONObject:response options:0 error:NULL];
        fwrite(json.bytes, 1, json.length, stdout);
        putchar('\n');
        fflush(stdout);
      }
    }
    free(line);
  }
  return 0;
}
