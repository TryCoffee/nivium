// Drives a running browser from the inside, as buttons.m does: DRIVE is a list of steps, one per ";".
//   wait SECONDS | move X Y | click X Y | right X Y | back X Y | forward X Y | wheel X Y DY | drag X Y X2 Y2 | type TEXT | key CODE [MODIFIERS] [TEXT] | pagetype TEXT | pageenter (both: into a Chromium page) | windows | shot FILE | mini | unmini | title | pointer | draws | quit
// X and Y are points from the window's upper left corner. MODIFIERS: any of s, c, a, m (shift, ctrl, option, command).
#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>
#import <objc/runtime.h>
#import <stdatomic.h>

static NSWindow *ours(void) {
  for (NSWindow *w in NSApp.windows)
    if ([w.className isEqual:@"WinitWindow"] && [w standardWindowButton:NSWindowCloseButton]) return w;
  return nil;
}
static void say(NSString *text) { fprintf(stdout, "%s\n", text.UTF8String); fflush(stdout); }
static void onMain(void (^f)(void)) { dispatch_sync(dispatch_get_main_queue(), f); }
// When the window drew itself, from the last key or button on.
static double drawTimes[400]; static atomic_int drawCount; static double inputAt;
static double ms(void) { return NSProcessInfo.processInfo.systemUptime * 1000; }
static void input(void) { atomic_store(&drawCount, 0); inputAt = ms(); }
static NSString *drawn(void) {
  NSMutableArray *a = [NSMutableArray new];
  for (int i = 0, n = atomic_load(&drawCount); i < n && i < 400; i++) if (drawTimes[i] >= inputAt) [a addObject:[NSString stringWithFormat:@"%.0f", drawTimes[i] - inputAt]];
  return a.count ? [a componentsJoinedByString:@" "] : @"none";
}
static void watchDraws(void) {
  Method m = class_getInstanceMethod(NSClassFromString(@"CAMetalLayer"), @selector(nextDrawable)); if (!m) return;
  id (*was)(id, SEL) = (void *)method_getImplementation(m);
  method_setImplementation(m, imp_implementationWithBlock(^id(id me) { int i = atomic_fetch_add(&drawCount, 1); if (i < 400) drawTimes[i] = ms(); return was(me, @selector(nextDrawable)); }));
}
static NSUInteger flags(NSString *m) {
  return ([m containsString:@"s"] ? NSEventModifierFlagShift : 0) | ([m containsString:@"c"] ? NSEventModifierFlagControl : 0) |
         ([m containsString:@"a"] ? NSEventModifierFlagOption : 0) | ([m containsString:@"m"] ? NSEventModifierFlagCommand : 0);
}
static int64_t side;   // which of a mouse's other buttons
static void mouse(NSEventType type, double x, double y, NSInteger clicks) {
  onMain(^{
    NSWindow *w = ours();
    BOOL right = type == NSEventTypeRightMouseDown || type == NSEventTypeRightMouseUp;
    NSPoint at = NSMakePoint(x, w.frame.size.height - y);
    NSEvent *e = [NSEvent mouseEventWithType:type location:at modifierFlags:0 timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:w.windowNumber
                                     context:nil eventNumber:7000 clickCount:clicks pressure:0];
    // Made that way it says "left button", whatever its type.
    BOOL other = type == NSEventTypeOtherMouseDown || type == NSEventTypeOtherMouseUp;
    if (right || other) { CGEventRef c = CGEventCreateCopy(e.CGEvent); CGEventSetIntegerValueField(c, kCGMouseEventButtonNumber, right ? 1 : side); e = [NSEvent eventWithCGEvent:c]; CFRelease(c); }
    if (type == NSEventTypeLeftMouseDown || type == NSEventTypeRightMouseDown) input();
    [NSApp postEvent:e atStart:NO];
  });
  usleep(20000);
}
// How many keys the window's view has got.
static int arrived;
static void counted(Class c, SEL which) {
  Method m = class_getInstanceMethod(c, which); void (*was)(id, SEL, NSEvent *) = (void *)method_getImplementation(m);
  IMP now = imp_implementationWithBlock(^(id me, NSEvent *e) { arrived++; was(me, which, e); });
  if (!class_addMethod(c, which, now, method_getTypeEncoding(m))) method_setImplementation(m, now);
}
// Shift, Ctrl, Option or Command going down or up, as a keyboard says it: without its release a page takes it for held.
static void modifiers(NSUInteger f, BOOL down) {
  const struct { NSUInteger flag; unsigned short code; } all[] = { { NSEventModifierFlagShift, 56 }, { NSEventModifierFlagControl, 59 }, { NSEventModifierFlagOption, 58 }, { NSEventModifierFlagCommand, 55 } };
  NSUInteger now = down ? 0 : f;
  for (int i = 0; i < 4; i++) {
    if (!(f & all[i].flag)) continue;
    now ^= all[i].flag; unsigned short code = all[i].code; NSUInteger held = now;
    onMain(^{
      NSEvent *e = [NSEvent keyEventWithType:NSEventTypeFlagsChanged location:NSZeroPoint modifierFlags:held timestamp:NSProcessInfo.processInfo.systemUptime
                                windowNumber:ours().windowNumber context:nil characters:@"" charactersIgnoringModifiers:@"" isARepeat:NO keyCode:code];
      if (NSApp.keyWindow) [NSApp sendEvent:e]; else [ours().contentView flagsChanged:e];
    });
    usleep(15000);
  }
}
static void key(unsigned short code, NSUInteger f, NSString *text, NSString *plain) {
  modifiers(f, YES);
  for (int up = 0; up < 2; up++) {
    onMain(^{
      NSEvent *e = [NSEvent keyEventWithType:up ? NSEventTypeKeyUp : NSEventTypeKeyDown location:NSZeroPoint modifierFlags:f timestamp:NSProcessInfo.processInfo.systemUptime
                                windowNumber:ours().windowNumber context:nil characters:text charactersIgnoringModifiers:plain isARepeat:NO keyCode:code];
      // The program is not in front: AppKit may have no window for keys then. A key that did not arrive that way is handed to the view.
      if (!up) input();
      int before = arrived; [NSApp sendEvent:e];
      if (NSApp.keyWindow || arrived != before || e.keyCode == 53) return;
      up ? [ours().contentView keyUp:e] : [ours().contentView keyDown:e];
    });
    usleep(15000);
  }
  modifiers(f, NO);
}
// A Chromium page has a window of its own, over ours: the keys meant for the page go to what has the keyboard there.
static NSView *pageIn(NSView *v) {
  if (v.hidden) return nil;
  if ([v.className containsString:@"RenderWidgetHost"]) return v;
  for (NSView *in in v.subviews.reverseObjectEnumerator) { NSView *found = pageIn(in); if (found) return found; }
  return nil;
}
static NSResponder *page(void) {
  for (NSWindow *w in NSApp.orderedWindows) {
    NSView *v = w != ours() && w.visible ? pageIn(w.contentView) : nil;
    if (v) { if (w.firstResponder != v) [w makeFirstResponder:v]; return v; }
  }
  return nil;
}
static void pageKey(unsigned short code, NSString *text) {
  for (int up = 0; up < 2; up++) {
    onMain(^{
      NSResponder *to = page(); if (!to) { if (!up) say(@"no page on screen"); return; }
      NSEvent *e = [NSEvent keyEventWithType:up ? NSEventTypeKeyUp : NSEventTypeKeyDown location:NSZeroPoint modifierFlags:0 timestamp:NSProcessInfo.processInfo.systemUptime
                                windowNumber:((NSView *)to).window.windowNumber context:nil characters:text charactersIgnoringModifiers:text isARepeat:NO keyCode:code];
      up ? [to keyUp:e] : [to keyDown:e];
    });
    usleep(15000);
  }
}
static unsigned short codeOf(unichar c) {
  static const char *rows = "asdfhgzxcv\0bqweryt123465=97-80]ou[ip\0lj'k;\\,/nm.\0 `";
  for (unsigned short i = 0; i < 51; i++) if (rows[i] && rows[i] == c) return i;
  return 0;
}
// By drive.sh's own camera: a picture taken from in here leaves out what other processes draw.
static void shot(NSString *path) {
  __block long number; onMain(^{ number = ours().windowNumber; });
  [[NSString stringWithFormat:@"%ld", number] writeToFile:[path stringByAppendingString:@".want"] atomically:YES encoding:NSUTF8StringEncoding error:nil];
  for (int i = 0; i < 80 && access(path.fileSystemRepresentation, F_OK); i++) usleep(50000);
  usleep(150000);
}
// The pointer our window's view asks for. (The program is not in front, so it is not the one on the screen.)
static NSString *pointer(void) {
  NSView *v = ours().contentView; __block NSCursor *asked = nil;
  Method m = class_getInstanceMethod(v.class, @selector(addCursorRect:cursor:)); IMP was = method_getImplementation(m);
  method_setImplementation(m, imp_implementationWithBlock(^(id me, NSRect r, NSCursor *c) { asked = c; }));
  [v resetCursorRects]; method_setImplementation(m, was);
  NSDictionary *names = @{ @"arrow": NSCursor.arrowCursor, @"text": NSCursor.IBeamCursor, @"hand": NSCursor.pointingHandCursor, @"grab": NSCursor.openHandCursor, @"cross": NSCursor.crosshairCursor };
  for (NSString *n in names) if ([asked isEqual:names[n]]) return n;
  return asked ? [@"other " stringByAppendingString:NSStringFromSize(asked.image.size)] : @"none";
}
static void step(NSString *line) {
  NSArray<NSString *> *w = [line componentsSeparatedByString:@" "];
  NSString *what = w[0];
  double (^n)(int) = ^(int i) { return i < (int)w.count ? w[i].doubleValue : 0; };
  if ([what isEqual:@"wait"]) usleep(n(1) * 1e6);
  else if ([what isEqual:@"move"]) mouse(NSEventTypeMouseMoved, n(1), n(2), 0);
  else if ([what isEqual:@"click"] || [what isEqual:@"right"]) {
    BOOL right = [what isEqual:@"right"];
    mouse(NSEventTypeMouseMoved, n(1), n(2), 0);
    mouse(right ? NSEventTypeRightMouseDown : NSEventTypeLeftMouseDown, n(1), n(2), 1);
    mouse(right ? NSEventTypeRightMouseUp : NSEventTypeLeftMouseUp, n(1), n(2), 1);
  } else if ([what isEqual:@"back"] || [what isEqual:@"forward"]) {
    side = [what isEqual:@"back"] ? 3 : 4;
    mouse(NSEventTypeMouseMoved, n(1), n(2), 0); mouse(NSEventTypeOtherMouseDown, n(1), n(2), 1); mouse(NSEventTypeOtherMouseUp, n(1), n(2), 1);
  } else if ([what isEqual:@"drag"]) {
    mouse(NSEventTypeMouseMoved, n(1), n(2), 0); mouse(NSEventTypeLeftMouseDown, n(1), n(2), 1);
    for (int i = 1; i <= 8; i++) mouse(NSEventTypeLeftMouseDragged, n(1) + (n(3) - n(1)) * i / 8, n(2) + (n(4) - n(2)) * i / 8, 1);
    mouse(NSEventTypeLeftMouseUp, n(3), n(4), 1);
  } else if ([what isEqual:@"wheel"]) {
    onMain(^{
      NSWindow *window = ours();
      CGEventRef e = CGEventCreateScrollWheelEvent(NULL, kCGScrollEventUnitPixel, 1, (int32_t)n(3));
      NSPoint screen = [window convertPointToScreen:NSMakePoint(n(1), window.frame.size.height - n(2))];
      CGEventSetLocation(e, CGPointMake(screen.x, NSMaxY(NSScreen.screens[0].frame) - screen.y));
      NSEvent *event = [NSEvent eventWithCGEvent:e];
      NSView *view = window.contentView; [view scrollWheel:event];
      CFRelease(e);
    });
  } else if ([what isEqual:@"type"]) {
    NSString *text = [line substringFromIndex:5];
    for (NSUInteger i = 0; i < text.length; i++) {
      NSString *c = [text substringWithRange:NSMakeRange(i, 1)], *plain = c.lowercaseString;
      key(codeOf([plain characterAtIndex:0]), [plain isEqual:c] ? 0 : NSEventModifierFlagShift, c, c);
    }
  } else if ([what isEqual:@"pagetype"]) {
    for (NSUInteger i = 9; i < line.length; i++) pageKey(codeOf([line characterAtIndex:i]), [line substringWithRange:NSMakeRange(i, 1)]);
  } else if ([what isEqual:@"pageenter"]) pageKey(36, @"\r");
  else if ([what isEqual:@"windows"]) onMain(^{ for (NSWindow *w in NSApp.windows) say([NSString stringWithFormat:@"window %@ %@ visible %d, keys to %@", w.className, NSStringFromRect(w.frame), w.visible, w.firstResponder.className]); });
  else if ([what isEqual:@"key"]) {
    static NSDictionary *own; own = @{ @36: @"\r", @48: @"\t", @51: @"\x7f", @53: @"\x1b", @123: @"\uf702", @124: @"\uf703", @125: @"\uf701", @126: @"\uf700" };
    NSString *text = w.count > 3 ? w[3] : own[@(w[1].intValue)] ?: @"";
    key(n(1), w.count > 2 ? flags(w[2]) : 0, text, text);
  } else if ([what isEqual:@"shot"]) shot(w[1]);
  else if ([what isEqual:@"mini"]) onMain(^{ [ours() miniaturize:nil]; });
  else if ([what isEqual:@"unmini"]) onMain(^{ [ours() deminiaturize:nil]; });
  else if ([what isEqual:@"title"]) onMain(^{ say([@"title: " stringByAppendingString:ours().title ?: @"-"]); });
  else if ([what isEqual:@"pointer"]) onMain(^{ say([@"pointer: " stringByAppendingString:pointer()]); });
  else if ([what isEqual:@"draws"]) say([NSString stringWithFormat:@"draws, ms after the last input: %@", drawn()]);
  else if ([what isEqual:@"layers"]) onMain(^{ NSMutableArray *l = [NSMutableArray new]; for (CALayer *x in ours().contentView.layer.sublayers) [l addObject:[x isKindOfClass:CAMetalLayer.class] ? @"ours" : @"page"]; say([@"layers from below: " stringByAppendingString:[l componentsJoinedByString:@" "]]); });
  else if ([what isEqual:@"quit"]) onMain(^{ [NSApp terminate:nil]; });
  else say([@"unknown step: " stringByAppendingString:line]);
}
// Behind the lock screen, too, it must draw.
static NSUInteger visible(id self, SEL s) { return NSWindowOcclusionStateVisible | 1 << 13; }
__attribute__((constructor)) static void start(void) {
  const char *steps = getenv("DRIVE");
  if (!steps || strstr(NSProcessInfo.processInfo.processName.UTF8String, "Helper")) return;
  NSString *all = @(steps);
  method_setImplementation(class_getInstanceMethod(NSWindow.class, @selector(occlusionState)), (IMP)visible);
  // Not to the programs it starts: they would drive themselves.
  unsetenv("DRIVE"); unsetenv("DYLD_INSERT_LIBRARIES");
  dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
    for (int i = 0; i < 100; i++) { __block BOOL there = NO; usleep(100000); onMain(^{ there = ours() != nil; }); if (there) break; }
    onMain(^{ watchDraws(); Class c = ours().contentView.class; if (c) { counted(c, @selector(keyDown:)); counted(c, @selector(keyUp:)); } });
    say([NSString stringWithFormat:@"pid %d", getpid()]);
    for (NSString *line in [all componentsSeparatedByString:@";"]) {
      NSString *s = [line stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceCharacterSet];
      if (s.length) step(s);
    }
    say(@"done");
  });
}
