// Drives a running browser from the inside, as buttons.m does: DRIVE is a list of steps, one per ";".
//   wait SECONDS | move X Y | click X Y | right X Y | wheel X Y DY | drag X Y X2 Y2 | type TEXT | key CODE [MODIFIERS] [TEXT] | shot FILE | title | quit
// X and Y are points from the window's upper left corner. MODIFIERS: any of s, c, a, m (shift, ctrl, option, command).
#import <AppKit/AppKit.h>
#import <objc/runtime.h>
#import <stdatomic.h>

static NSWindow *ours(void) {
  for (NSWindow *w in NSApp.windows)
    if ([w.className isEqual:@"WinitWindow"] && [w standardWindowButton:NSWindowCloseButton]) return w;
  return nil;
}
static void say(NSString *text) { fprintf(stdout, "%s\n", text.UTF8String); fflush(stdout); }
static void onMain(void (^f)(void)) { dispatch_sync(dispatch_get_main_queue(), f); }
static NSUInteger flags(NSString *m) {
  return ([m containsString:@"s"] ? NSEventModifierFlagShift : 0) | ([m containsString:@"c"] ? NSEventModifierFlagControl : 0) |
         ([m containsString:@"a"] ? NSEventModifierFlagOption : 0) | ([m containsString:@"m"] ? NSEventModifierFlagCommand : 0);
}
static void mouse(NSEventType type, double x, double y, NSInteger clicks) {
  onMain(^{
    NSWindow *w = ours();
    BOOL right = type == NSEventTypeRightMouseDown || type == NSEventTypeRightMouseUp;
    NSPoint at = NSMakePoint(x, w.frame.size.height - y);
    NSEvent *e = [NSEvent mouseEventWithType:type location:at modifierFlags:0 timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:w.windowNumber
                                     context:nil eventNumber:7000 clickCount:clicks pressure:0];
    // Made that way it says "left button", whatever its type.
    if (right) { CGEventRef c = CGEventCreateCopy(e.CGEvent); CGEventSetIntegerValueField(c, kCGMouseEventButtonNumber, 1); e = [NSEvent eventWithCGEvent:c]; CFRelease(c); }
    [NSApp postEvent:e atStart:NO];
  });
  usleep(20000);
}
static void key(unsigned short code, NSUInteger f, NSString *text, NSString *plain) {
  for (int up = 0; up < 2; up++) {
    onMain(^{
      NSEvent *e = [NSEvent keyEventWithType:up ? NSEventTypeKeyUp : NSEventTypeKeyDown location:NSZeroPoint modifierFlags:f timestamp:NSProcessInfo.processInfo.systemUptime
                                windowNumber:ours().windowNumber context:nil characters:text charactersIgnoringModifiers:plain isARepeat:NO keyCode:code];
      // The program is not in front, and AppKit has no window for keys then: past it, but through the program's own notes.
      if (NSApp.keyWindow) { [NSApp sendEvent:e]; return; }
      [NSApp sendEvent:e];
      if (e.keyCode != 53) up ? [ours().contentView keyUp:e] : [ours().contentView keyDown:e];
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
  } else if ([what isEqual:@"key"]) {
    static NSDictionary *own; own = @{ @36: @"\r", @48: @"\t", @51: @"\x7f", @53: @"\x1b", @123: @"\uf702", @124: @"\uf703", @125: @"\uf701", @126: @"\uf700" };
    NSString *text = w.count > 3 ? w[3] : own[@(w[1].intValue)] ?: @"";
    key(n(1), w.count > 2 ? flags(w[2]) : 0, text, text);
  } else if ([what isEqual:@"shot"]) shot(w[1]);
  else if ([what isEqual:@"title"]) onMain(^{ say([@"title: " stringByAppendingString:ours().title ?: @"-"]); });
  else if ([what isEqual:@"pointer"]) onMain(^{ say([NSString stringWithFormat:@"pointer: %@", [NSCursor.currentCursor isEqual:NSCursor.IBeamCursor] ? @"text" : [NSCursor.currentCursor isEqual:NSCursor.pointingHandCursor] ? @"hand" : [NSCursor.currentCursor isEqual:NSCursor.arrowCursor] ? @"arrow" : @"other"]); });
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
    say([NSString stringWithFormat:@"pid %d", getpid()]);
    for (NSString *line in [all componentsSeparatedByString:@";"]) {
      NSString *s = [line stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceCharacterSet];
      if (s.length) step(s);
    }
    say(@"done");
  });
}
