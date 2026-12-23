// Verify the AppKit controls route to the WKWebView attached to this window.
#import <AppKit/AppKit.h>
#import <WebKit/WebKit.h>

extern void evoninfer_install_toolbar(void *window, void *webView);

static BOOL WaitFor(BOOL (^predicate)(void)) {
  NSDate *deadline = [NSDate dateWithTimeIntervalSinceNow:12];
  while (!predicate() && [deadline timeIntervalSinceNow] > 0) {
    [[NSRunLoop currentRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.02]];
  }
  return predicate();
}

static BOOL AtLeadingEdge(NSWindow *window, NSButton *work, NSButton *server) {
  [window.contentView.superview layoutSubtreeIfNeeded];
  NSButton *zoom = [window standardWindowButton:NSWindowZoomButton];
  NSRect traffic = [zoom convertRect:zoom.bounds toView:nil];
  NSRect first = [work convertRect:work.bounds toView:nil];
  NSRect second = [server convertRect:server.bounds toView:nil];
  CGFloat leading = NSMinX(first) - NSMaxX(traffic);
  CGFloat gap = NSMinX(second) - NSMaxX(first);
  return leading >= 14 && leading < 60 && gap >= 8 && gap <= 14 &&
      work.imageHugsTitle && server.imageHugsTitle &&
      NSWidth(first) >= work.fittingSize.width + 12 && NSWidth(second) >= server.fittingSize.width + 12 &&
      NSHeight(first) >= 30 && NSHeight(first) <= 34;
}

// Compare in window coordinates. A readable picker can still cover the page.
static BOOL PageFits(NSWindow *window, WKWebView *view) {
  [window.contentView.superview layoutSubtreeIfNeeded];
  NSRect page = [view convertRect:view.bounds toView:nil];
  NSRect available = window.contentLayoutRect;
  if (NSIsEmptyRect(page) || !NSContainsRect(NSInsetRect(available, -0.5, -0.5), page) ||
      !NSContainsRect(NSInsetRect(page, -0.5, -0.5), available)) {
    NSLog(@"WebKit %@ must fill unobscured content %@", NSStringFromRect(page), NSStringFromRect(available));
    return NO;
  }
  return YES;
}

static CGFloat Luminance(NSColor *color) {
  NSColor *rgb = [color colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
  CGFloat (^linear)(CGFloat) = ^CGFloat(CGFloat c) {
    return c <= 0.04045 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4);
  };
  return 0.2126 * linear(rgb.redComponent) + 0.7152 * linear(rgb.greenComponent) + 0.0722 * linear(rgb.blueComponent);
}

static BOOL Readable(NSView *picker, BOOL dark, NSString *name) {
  [picker layoutSubtreeIfNeeded];
  NSBitmapImageRep *bitmap = [picker bitmapImageRepForCachingDisplayInRect:picker.bounds];
  [picker cacheDisplayInRect:picker.bounds toBitmapImageRep:bitmap];
  NSString *folder = NSProcessInfo.processInfo.environment[@"EVON_VISUAL_EVIDENCE"];
  if (folder) {
    NSString *path = [folder stringByAppendingPathComponent:[name stringByAppendingPathExtension:@"png"]];
    [[bitmap representationUsingType:NSBitmapImageFileTypePNG properties:@{}] writeToFile:path atomically:YES];
  }
  CGFloat scale = bitmap.pixelsWide / NSWidth(picker.bounds);
  for (NSButton *button in picker.subviews) {
    // Sample the button face, then the title region without the icon or underline.
    NSInteger y = bitmap.pixelsHigh / 2;
    NSColor *face = [bitmap colorAtX:(NSMinX(button.frame) + 5) * scale y:y];
    CGFloat base = Luminance(face);
    if (face.alphaComponent < 0.99 || (base < 0.5) != dark) return NO;
    NSInteger ink = 0;
    for (NSInteger i = y - 6 * scale; i < y + 6 * scale; i++) {
      for (NSInteger j = (NSMinX(button.frame) + 34) * scale; j < (NSMaxX(button.frame) - 6) * scale; j++) {
        CGFloat text = Luminance([bitmap colorAtX:j y:i]);
        if ((MAX(text, base) + 0.05) / (MIN(text, base) + 0.05) >= 4.5) ink++;
      }
    }
    if (ink < 15 * scale * scale) return NO;
  }
  return YES;
}

// Model AppKit hosting the accessory on a separate, opposite-color surface.
static BOOL CheckDetachedPicker(NSWindow *window, BOOL dark) {
  NSTitlebarAccessoryViewController *accessory = window.titlebarAccessoryViewControllers.firstObject;
  NSWindow *host = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 1512, 500)
                                              styleMask:NSWindowStyleMaskTitled
                                                backing:NSBackingStoreBuffered defer:NO];
  host.appearance = [NSAppearance appearanceNamed:dark ? NSAppearanceNameAqua : NSAppearanceNameDarkAqua];
  host.backgroundColor = dark ? NSColor.whiteColor : NSColor.blackColor;
  host.titlebarAppearsTransparent = YES;
  [window removeTitlebarAccessoryViewControllerAtIndex:0];
  [host addTitlebarAccessoryViewController:accessory];
  [host.contentView.superview layoutSubtreeIfNeeded];
  BOOL ok = accessory.view.window == host && Readable(accessory.view, dark, dark ? @"on-white" : @"on-black");
  [host removeTitlebarAccessoryViewControllerAtIndex:0];
  [window addTitlebarAccessoryViewController:accessory];
  return ok && accessory.view.window == window;
}

static BOOL SetTone(WKWebView *view, NSView *picker, NSString *tone, NSAppearanceName expected) {
  NSString *script = [NSString stringWithFormat:@"webkit.messageHandlers.evonWorkspaceMode.postMessage({tone:'%@'})", tone];
  [view evaluateJavaScript:script completionHandler:nil];
  return WaitFor(^BOOL {
    return !expected ? !view.window.appearance && !picker.appearance :
        [view.window.appearance.name isEqual:expected] && [picker.appearance.name isEqual:expected];
  });
}

// Opt in on a local Mac. Headless builders still check both rendered themes.
static BOOL ToggleFullScreen(NSWindow *window, BOOL entering) {
  __block BOOL done = NO;
  NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
  NSNotificationName notification = entering ? NSWindowDidEnterFullScreenNotification : NSWindowDidExitFullScreenNotification;
  id token = [center addObserverForName:notification object:window queue:nil usingBlock:^(NSNotification *note) {
    done = YES;
  }];
  [window toggleFullScreen:nil];
  // A real Spaces transition also needs AppKit events, beyond WebKit callbacks.
  NSDate *deadline = [NSDate dateWithTimeIntervalSinceNow:8];
  while (!done && deadline.timeIntervalSinceNow > 0) {
    NSEvent *event = [NSApp nextEventMatchingMask:NSEventMaskAny
                                      untilDate:[NSDate dateWithTimeIntervalSinceNow:0.02]
                                         inMode:NSDefaultRunLoopMode dequeue:YES];
    if (event) [NSApp sendEvent:event];
    [NSApp updateWindows];
  }
  [center removeObserver:token];
  if (!done) NSLog(@"No %@. Window %@, visible %d, active %d", notification,
                   NSStringFromRect(window.frame), window.visible, NSApp.active);
  return done && !!(window.styleMask & NSWindowStyleMaskFullScreen) == entering;
}

int main(void) {
  @autoreleasepool {
    [NSApplication sharedApplication];
    BOOL fullscreen = [NSProcessInfo.processInfo.environment[@"EVON_TEST_FULLSCREEN"] boolValue];
    [NSApp setActivationPolicy:fullscreen ? NSApplicationActivationPolicyRegular : NSApplicationActivationPolicyAccessory];
    if (fullscreen) [NSApp finishLaunching];
    NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 800, 500)
                                                   styleMask:(NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                                                              NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable)
                                                     backing:NSBackingStoreBuffered
                                                       defer:NO];
    WKWebView *view = [[WKWebView alloc] initWithFrame:window.contentView.bounds];
    // Wry adds an autoresizing WKWebView inside a separate content view.
    view.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    [window.contentView addSubview:view];
    evoninfer_install_toolbar((__bridge void *)window, (__bridge void *)view);
    if (window.titlebarAccessoryViewControllers.count != 1 || window.toolbar.items.count != 1) return 1;
    NSView *picker = window.titlebarAccessoryViewControllers.firstObject.view;
    NSButton *work = (NSButton *)picker.subviews[0];
    NSButton *server = (NSButton *)picker.subviews[1];
    if (![work.title isEqual:@"Work"] || ![server.title isEqual:@"Server"] ||
        !work.image || !server.image || work.state != NSControlStateValueOn ||
        !AtLeadingEdge(window, work, server)) return 5;
    if (!PageFits(window, view)) return 21;
    [window setContentSize:NSMakeSize(1280, 850)];
    if (!AtLeadingEdge(window, work, server)) return 8;
    if (!Readable(picker, YES, @"work-dark")) return 10;
    if (!CheckDetachedPicker(window, YES)) return 19;
    [view loadHTMLString:
              @"<script>const events=[];"
               "addEventListener('evoninfer-sidebar',()=>events.push('sidebar'));"
               "addEventListener('evoninfer-inspector',()=>events.push('inspector'));"
               "const state=(mode,inspector)=>webkit.messageHandlers.evonWorkspaceMode.postMessage({mode,inspector});"
               "addEventListener('evon-workspace-mode',e=>{events.push(e.detail);state(e.detail,false)});"
               "state('server',true);</script>"
                 baseURL:nil];
    if (!WaitFor(^BOOL {
          return !view.loading && view.estimatedProgress == 1.0;
        }))
      return 2;
    if (!WaitFor(^BOOL { return server.state == NSControlStateValueOn && window.toolbar.items.count == 3; })) return 6;
    if (!PageFits(window, view)) return 22;
    // Exercise an edge-to-edge host even on builders without a Spaces desktop.
    NSWindowStyleMask original = window.styleMask;
    window.styleMask |= NSWindowStyleMaskFullSizeContentView;
    if (!PageFits(window, view)) return 23;
    [window setContentSize:NSMakeSize(720, 500)];
    if (!PageFits(window, view)) return 24;
    window.styleMask = original;
    [window setContentSize:NSMakeSize(1280, 850)];
    if (!PageFits(window, view)) return 25;
    if (fullscreen) {
      window.collectionBehavior = NSWindowCollectionBehaviorFullScreenPrimary;
      [window center];
      [window makeKeyAndOrderFront:nil];
      if (!ToggleFullScreen(window, YES)) return 15;
      if (!PageFits(window, view)) return 26;
      if (picker.hiddenOrHasHiddenAncestor || !picker.window.visible || !Readable(picker, YES, @"fullscreen-server")) return 16;
    }
    if (!SetTone(view, picker, @"light", NSAppearanceNameAqua) || !Readable(picker, NO, @"server-light")) return 11;
    if (!fullscreen && !CheckDetachedPicker(window, NO)) return 20;
    for (NSToolbarItem *item in window.toolbar.items) {
      if (item.action && ![NSApp sendAction:item.action to:item.target from:item]) return 3;
    }
    [work performClick:nil];
    if (!WaitFor(^BOOL { return work.state == NSControlStateValueOn && window.toolbar.items.count == 1; })) return 7;
    if (!Readable(picker, NO, @"work-light")) return 12;
    if (!PageFits(window, view)) return 27;
    [server performClick:nil];
    if (!WaitFor(^BOOL { return server.state == NSControlStateValueOn && window.toolbar.items.count == 2; })) return 9;
    if (!PageFits(window, view)) return 28;
    if (!SetTone(view, picker, @"dark", NSAppearanceNameDarkAqua) || !Readable(picker, YES, @"server-dark")) return 13;
    if (fullscreen) {
      if (!ToggleFullScreen(window, NO)) return 17;
      if (!PageFits(window, view)) return 29;
      if (!AtLeadingEdge(window, work, server) || !Readable(picker, YES, @"restored-server")) return 18;
      [window orderOut:nil];
    }
    if (!SetTone(view, picker, @"system", nil)) return 14;
    __block NSString *received;
    [view evaluateJavaScript:@"events.join(',')"
           completionHandler:^(id value, NSError *error) {
             received = error ? @"error" : value;
           }];
    if (!WaitFor(^BOOL {
          return received != nil;
        }) ||
        ![received isEqualToString:@"sidebar,inspector,bot,server"])
      return 4;
    puts("The leading Work and Server controls stayed beside the traffic lights at both window sizes. WebKit and context actions synchronized.");
    return 0;
  }
}
