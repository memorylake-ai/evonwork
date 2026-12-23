// Copyright 2026 evoninfer contributors
// SPDX-License-Identifier: Apache-2.0
#import <AppKit/AppKit.h>
#import <WebKit/WebKit.h>
#import <objc/runtime.h>

static NSToolbarItemIdentifier const SidebarItem = @"app.evoninfer.sidebar";
static NSToolbarItemIdentifier const InspectorItem = @"app.evoninfer.inspector";

// Wry exposes only a URL in its policy callback. WebKit supplies the frame
// identity here, so only the authenticated wrapper may open an agent origin.
// All main-frame decisions still go through the original Tauri policy.
@interface EvoninferFramePolicy : NSObject <WKNavigationDelegate>
@property(nonatomic, strong) id<WKNavigationDelegate> original;
@property(nonatomic, copy) NSURL *gateway;
@end

static BOOL SameOrigin(NSURL *a, NSURL *b) {
  return a && b && [a.scheme isEqual:b.scheme] && [a.host isEqual:b.host] && [a.port isEqual:b.port];
}

@implementation EvoninferFramePolicy
- (BOOL)respondsToSelector:(SEL)selector {
  return [super respondsToSelector:selector] || [self.original respondsToSelector:selector];
}
- (id)forwardingTargetForSelector:(SEL)selector {
  return [self.original respondsToSelector:selector] ? self.original : [super forwardingTargetForSelector:selector];
}
- (void)webView:(WKWebView *)view decidePolicyForNavigationAction:(WKNavigationAction *)action
    decisionHandler:(void (^)(WKNavigationActionPolicy))decision {
  NSURL *dest = action.request.URL;
  NSURL *source = action.sourceFrame.request.URL;
  if (action.targetFrame && !action.targetFrame.mainFrame) {
    // Work renders generated documents in an opaque sandbox. Only the
    // authenticated editor can create one. Never grant it file navigation.
    if ([dest.absoluteString isEqual:@"about:srcdoc"] && SameOrigin(source, self.gateway)) {
      decision(WKNavigationActionPolicyAllow);
      return;
    }
    if ([source.absoluteString isEqual:@"about:srcdoc"]) {
      decision(WKNavigationActionPolicyCancel);
      return;
    }
    BOOL loopback = [dest.scheme isEqual:@"http"] && [dest.host isEqual:@"127.0.0.1"] && dest.port;
    if (loopback && [dest.path isEqual:@"/_entry"] && SameOrigin(source, view.URL) &&
        [source.path isEqual:@"/bot/frame"]) {
      self.gateway = dest;
      decision(WKNavigationActionPolicyAllow);
      return;
    }
    if (SameOrigin(dest, self.gateway)) {
      decision(WKNavigationActionPolicyAllow);
      return;
    }
  }
  if ([self.original respondsToSelector:_cmd])
    [self.original webView:view decidePolicyForNavigationAction:action decisionHandler:decision];
  else
    decision(SameOrigin(dest, view.URL) ? WKNavigationActionPolicyAllow : WKNavigationActionPolicyCancel);
}
@end

// AppKit can move the accessory onto a separate full-screen toolbar surface.
// Paint both modes on a known opaque canvas even if that surface is white.
@interface EvonWorkspacePicker : NSView
@property(nonatomic, strong) NSColor *canvas;
@end

@implementation EvonWorkspacePicker
- (void)drawRect:(NSRect)dirtyRect {
  [self.canvas setFill];
  NSRect face = NSInsetRect(NSUnionRect(self.subviews.firstObject.frame, self.subviews.lastObject.frame), -2, 0);
  [[NSBezierPath bezierPathWithRoundedRect:face xRadius:9 yRadius:9] fill];
}
@end

@interface EvonWorkspaceButton : NSButton
@end

@implementation EvonWorkspaceButton
- (void)drawRect:(NSRect)dirtyRect {
  if (self.state == NSControlStateValueOn) {
    NSRect face = NSInsetRect(self.bounds, 1, 3);
    [[NSColor.systemTealColor colorWithAlphaComponent:0.16] setFill];
    [[NSBezierPath bezierPathWithRoundedRect:face xRadius:7 yRadius:7] fill];
    CGFloat y = self.isFlipped ? NSMaxY(face) - 3.0 : NSMinY(face) + 1.0;
    NSRect line = NSMakeRect(NSMidX(face) - 10, y, 20, 2);
    [NSColor.systemTealColor setFill];
    [[NSBezierPath bezierPathWithRoundedRect:line xRadius:1 yRadius:1] fill];
  }
  [super drawRect:dirtyRect];
}
@end

@interface EvoninferWorkspaceToolbar : NSObject <NSToolbarDelegate, WKScriptMessageHandler>
@property(nonatomic, weak) WKWebView *webView;
@property(nonatomic, weak) NSToolbar *toolbar;
@property(nonatomic, strong) NSArray<NSButton *> *modes;
@end

@implementation EvoninferWorkspaceToolbar

- (NSArray<NSToolbarItemIdentifier> *)toolbarAllowedItemIdentifiers:(NSToolbar *)toolbar {
  return @[ NSToolbarFlexibleSpaceItemIdentifier, SidebarItem, InspectorItem ];
}

- (NSArray<NSToolbarItemIdentifier> *)toolbarDefaultItemIdentifiers:(NSToolbar *)toolbar {
  return @[ NSToolbarFlexibleSpaceItemIdentifier ];
}

- (NSToolbarItem *)toolbar:(NSToolbar *)toolbar
        itemForItemIdentifier:(NSToolbarItemIdentifier)identifier
    willBeInsertedIntoToolbar:(BOOL)inserted {
  BOOL sidebar = [identifier isEqualToString:SidebarItem];
  if (!sidebar && ![identifier isEqualToString:InspectorItem]) return nil;
  NSToolbarItem *item = [[NSToolbarItem alloc] initWithItemIdentifier:identifier];
  item.label = sidebar ? @"Toggle navigation" : @"Toggle API inspector";
  item.toolTip = item.label;
  item.image = [NSImage imageWithSystemSymbolName:sidebar ? @"sidebar.left" : @"sidebar.right"
                         accessibilityDescription:item.label];
  item.bordered = YES;
  item.target = self;
  item.action = sidebar ? @selector(toggleSidebar:) : @selector(toggleInspector:);
  return item;
}

- (void)toggleSidebar:(id)sender {
  [self.webView evaluateJavaScript:@"window.dispatchEvent(new Event('evoninfer-sidebar'))"
                 completionHandler:nil];
}

- (void)toggleInspector:(id)sender {
  [self.webView evaluateJavaScript:@"window.dispatchEvent(new Event('evoninfer-inspector'))"
                 completionHandler:nil];
}

- (NSButton *)modeButton:(NSString *)label symbol:(NSString *)symbol help:(NSString *)help {
  EvonWorkspaceButton *button = [EvonWorkspaceButton buttonWithTitle:label target:self action:@selector(selectMode:)];
  button.bordered = NO;
  button.font = [NSFont systemFontOfSize:13 weight:NSFontWeightMedium];
  button.image = [NSImage imageWithSystemSymbolName:symbol accessibilityDescription:nil];
  button.symbolConfiguration = [NSImageSymbolConfiguration configurationWithPointSize:13 weight:NSFontWeightMedium];
  button.imagePosition = NSImageLeading;
  button.imageHugsTitle = YES;
  button.contentTintColor = NSColor.labelColor;
  button.attributedTitle = [[NSAttributedString alloc] initWithString:label attributes:@{
    NSFontAttributeName: button.font, NSForegroundColorAttributeName: NSColor.labelColor
  }];
  button.toolTip = help;
  [button setAccessibilityRole:NSAccessibilityRadioButtonRole];
  [button setAccessibilityLabel:label];
  return button;
}

- (void)installWorkspacePicker:(NSWindow *)window {
  NSButton *work = [self modeButton:@"Work" symbol:@"bubble.left.and.bubble.right" help:@"Chat and work with files"];
  NSButton *server = [self modeButton:@"Server" symbol:@"server.rack" help:@"Manage models, API keys and traces"];
  self.modes = @[ work, server ];
  work.state = NSControlStateValueOn;
  // A leading title-bar accessory follows the traffic lights when the window resizes.
  // Ordinary toolbar items can be moved into the trailing group or overflow menu.
  NSTitlebarAccessoryViewController *picker = [NSTitlebarAccessoryViewController new];
  picker.layoutAttribute = NSLayoutAttributeLeft;
  const CGFloat leading = 15, gap = 8, trailing = 8, height = 32;
  const CGFloat workWidth = 84, serverWidth = 94;
  EvonWorkspacePicker *group = [[EvonWorkspacePicker alloc] initWithFrame:
      NSMakeRect(0, 0, leading + workWidth + gap + serverWidth + trailing, height)];
  group.canvas = window.backgroundColor;
  [group setAccessibilityRole:NSAccessibilityRadioGroupRole];
  [group setAccessibilityLabel:@"Workspace"];
  [group setAccessibilityElement:YES];
  work.frame = NSMakeRect(leading, 0, workWidth, height);
  server.frame = NSMakeRect(NSMaxX(work.frame) + gap, 0, serverWidth, height);
  // AppKit may give the accessory extra vertical space in full screen.
  for (NSButton *button in self.modes) {
    button.autoresizingMask = NSViewMinYMargin | NSViewMaxYMargin;
    [group addSubview:button];
  }
  picker.view = group;
  [window addTitlebarAccessoryViewController:picker];
}

- (void)applyTone:(NSString *)tone {
  NSWindow *window = self.webView.window;
  NSAppearance *appearance = nil;
  if ([tone isEqual:@"dark"]) appearance = [NSAppearance appearanceNamed:NSAppearanceNameDarkAqua];
  else if ([tone isEqual:@"light"]) appearance = [NSAppearance appearanceNamed:NSAppearanceNameAqua];
  else if (![tone isEqual:@"system"]) return;
  // Clear both overrides for System so WebKit can follow OS changes again.
  window.appearance = appearance;
  self.modes.firstObject.superview.appearance = appearance;
}

- (void)setItem:(NSToolbarItemIdentifier)identifier visible:(BOOL)visible {
  NSArray *items = [self.toolbar.items valueForKey:@"itemIdentifier"];
  NSUInteger index = [items indexOfObject:identifier];
  if (visible && index == NSNotFound) {
    NSUInteger inspector = [items indexOfObject:InspectorItem];
    NSUInteger slot = [identifier isEqual:SidebarItem] && inspector != NSNotFound ? inspector : items.count;
    [self.toolbar insertItemWithItemIdentifier:identifier atIndex:slot];
  } else if (!visible && index != NSNotFound) {
    [self.toolbar removeItemAtIndex:index];
  }
}

- (void)selectMode:(NSButton *)sender {
  NSString *script = sender == self.modes.firstObject
      ? @"window.dispatchEvent(new CustomEvent('evon-workspace-mode',{detail:'bot'}))"
      : @"window.dispatchEvent(new CustomEvent('evon-workspace-mode',{detail:'server'}))";
  [self.webView evaluateJavaScript:script completionHandler:nil];
}

- (void)userContentController:(WKUserContentController *)controller
      didReceiveScriptMessage:(WKScriptMessage *)message {
  if (!message.frameInfo.isMainFrame || message.webView != self.webView ||
      ![message.body isKindOfClass:NSDictionary.class]) return;
  NSDictionary *state = message.body;
  if (state[@"tone"]) [self applyTone:state[@"tone"]];
  BOOL work = [state[@"mode"] isEqual:@"bot"];
  if (!work && ![state[@"mode"] isEqual:@"server"]) return;
  self.modes[0].state = work ? NSControlStateValueOn : NSControlStateValueOff;
  self.modes[1].state = work ? NSControlStateValueOff : NSControlStateValueOn;
  [self setItem:SidebarItem visible:!work];
  [self setItem:InspectorItem visible:[state[@"inspector"] isEqual:@YES]];
}

@end

void evoninfer_install_toolbar(void *windowPointer, void *webViewPointer) {
  NSWindow *window = (__bridge NSWindow *)windowPointer;
  WKWebView *webView = (__bridge WKWebView *)webViewPointer;
  if (!window || !webView) return;
  if (webView.navigationDelegate) {
    EvoninferFramePolicy *policy = [EvoninferFramePolicy new];
    policy.original = webView.navigationDelegate;
    static char policyKey;
    objc_setAssociatedObject(webView, &policyKey, policy, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    webView.navigationDelegate = policy;
  }
  EvoninferWorkspaceToolbar *delegate = [EvoninferWorkspaceToolbar new];
  delegate.webView = webView;
  [webView.configuration.userContentController addScriptMessageHandler:delegate name:@"evonWorkspaceMode"];
  NSToolbar *toolbar = [[NSToolbar alloc] initWithIdentifier:@"app.evoninfer.workspace"];
  toolbar.delegate = delegate;
  toolbar.displayMode = NSToolbarDisplayModeIconOnly;
  delegate.toolbar = toolbar;
  // NSToolbar.delegate is weak. Keep the target for exactly this toolbar's lifetime.
  static char delegateKey;
  objc_setAssociatedObject(toolbar, &delegateKey, delegate, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
  window.toolbarStyle = NSWindowToolbarStyleUnifiedCompact;
  window.titleVisibility = NSWindowTitleHidden;
  // Match the two --canvas colors in refract.css across title-bar transitions.
  window.backgroundColor = [NSColor colorWithName:nil dynamicProvider:^NSColor *(NSAppearance *appearance) {
    NSAppearanceName match = [appearance bestMatchFromAppearancesWithNames:@[NSAppearanceNameDarkAqua, NSAppearanceNameAqua]];
    return [match isEqual:NSAppearanceNameDarkAqua]
        ? [NSColor colorWithSRGBRed:21/255.0 green:25/255.0 blue:37/255.0 alpha:1]
        : [NSColor colorWithSRGBRed:238/255.0 green:241/255.0 blue:245/255.0 alpha:1];
  }];
  window.titlebarAppearsTransparent = YES;
  webView.underPageBackgroundColor = window.backgroundColor;
  window.toolbar = toolbar;
  [delegate installWorkspacePicker:window];
  // Wry normally resizes WebKit to the entire content view. When AppKit
  // extends that view under the toolbar, keep the page in the visible rect.
  // The guide also tracks toolbar height changes and full-screen transitions.
  id guide = window.contentLayoutGuide;
  if (guide && webView.superview == window.contentView) {
    webView.translatesAutoresizingMaskIntoConstraints = NO;
    [NSLayoutConstraint activateConstraints:@[
      [webView.topAnchor constraintEqualToAnchor:[guide topAnchor]],
      [webView.bottomAnchor constraintEqualToAnchor:[guide bottomAnchor]],
      [webView.leadingAnchor constraintEqualToAnchor:[guide leadingAnchor]],
      [webView.trailingAnchor constraintEqualToAnchor:[guide trailingAnchor]],
    ]];
  }
  [delegate applyTone:@"dark"]; // Match the initial document before settings load.
}
