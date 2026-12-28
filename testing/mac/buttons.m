// Clicks on the close, minimise and zoom buttons of a running browser and quits it, from the inside: no
// permission needed, and the real pointer stays where it is. Loaded by buttons.sh into a copy with a
// profile of its own. Hook nothing on the buttons themselves: AppKit then treats them in another way.
#import <AppKit/AppKit.h>
#import <objc/runtime.h>
#import <stdatomic.h>

static char out[1024];
static int asked, calls;
static atomic_int down;

static void say(NSString *text) {
  FILE *f = fopen(out, "a");
  if (f) { fprintf(f, "%s\n", text.UTF8String); fclose(f); }
}
static NSWindow *ours(void) {
  for (NSWindow *w in NSApp.windows)
    if ([w.className isEqual:@"WinitWindow"] && [w standardWindowButton:NSWindowCloseButton]) return w;
  return nil;
}
static void later(double s, void (^f)(void)) {
  dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(s * NSEC_PER_SEC)), dispatch_get_main_queue(), f);
}
static BOOL refuse(id self, SEL s, id window) { asked++; return NO; }
static void countCall(id self, SEL s, id sender) { calls++; }
static NSUInteger pressedNow(id c, SEL s) { return down > 0; }

// Presses the button for so long, and lets go so far beside it: the way there counts, not only its end.
static void press(NSWindowButton which, double held, NSPoint beside) {
  NSWindow *w = ours();
  if (!w) return;
  NSButton *b = [w standardWindowButton:which];
  NSPoint at = [b convertPoint:NSMakePoint(NSMidX(b.bounds), NSMidY(b.bounds)) toView:nil];
  NSInteger n = w.windowNumber;
  NSEvent *(^make)(NSEventType, NSPoint) = ^(NSEventType t, NSPoint p) {
    return [NSEvent mouseEventWithType:t location:p modifierFlags:0 timestamp:NSProcessInfo.processInfo.systemUptime
                          windowNumber:n context:nil eventNumber:7000 clickCount:1 pressure:t != NSEventTypeLeftMouseUp];
  };
  dispatch_queue_t q = dispatch_get_global_queue(QOS_CLASS_USER_INTERACTIVE, 0);
  dispatch_async(q, ^{ down = 1; [NSApp postEvent:make(NSEventTypeLeftMouseDown, at) atStart:NO]; });
  for (int i = 1; i <= 4 && (beside.x || beside.y); i++)
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(held * i / 5 * NSEC_PER_SEC)), q, ^{
      [NSApp postEvent:make(NSEventTypeLeftMouseDragged, NSMakePoint(at.x + beside.x * i / 4, at.y + beside.y * i / 4)) atStart:NO];
    });
  dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(held * NSEC_PER_SEC)), q, ^{
    down = 0;
    [NSApp postEvent:make(NSEventTypeLeftMouseUp, NSMakePoint(at.x + beside.x, at.y + beside.y)) atStart:NO];
  });
}
// One after the other, each at another moment of the browser's 4 ms timer. Timers would come late and
// together in a program that is not in front.
static void presses(int n, NSWindowButton which, double held, NSPoint beside, void (^done)(void)) {
  [NSThread detachNewThreadWithBlock:^{
    for (int i = 0; i < n; i++) {
      dispatch_sync(dispatch_get_main_queue(), ^{ press(which, held, beside); });
      usleep((useconds_t)((held + .2 + (i % 7) * .0013) * 1e6));
    }
    usleep(200000);
    dispatch_async(dispatch_get_main_queue(), done);
  }];
}
static void instead(Class c, SEL s, IMP f) { class_replaceMethod(c, s, f, method_getTypeEncoding(class_getInstanceMethod(c, s))); }
static void check(NSString *what, int got, int want) { say([NSString stringWithFormat:@"%@ %@: %d of %d", got == want ? @"PASS" : @"FAIL", what, got, want]); }

static void clicks(void) {
  instead([ours().delegate class], @selector(windowShouldClose:), (IMP)refuse);
  instead([ours() class], @selector(miniaturize:), (IMP)countCall);
  instead([ours() class], [ours() standardWindowButton:NSWindowZoomButton].action, (IMP)countCall);
  presses(20, NSWindowCloseButton, .09, NSZeroPoint, ^{ check(@"close clicks", asked, 20); asked = 0;
    presses(20, NSWindowCloseButton, .012, NSZeroPoint, ^{ check(@"quick close clicks", asked, 20); asked = 0;
      presses(3, NSWindowCloseButton, 1, NSZeroPoint, ^{ check(@"slow close clicks", asked, 3); asked = 0;
        presses(5, NSWindowCloseButton, .09, NSMakePoint(200, -200), ^{ check(@"let go elsewhere", asked, 0);
          // macOS switches this button off itself while another program fills the screen: nothing to check then.
          BOOL off = ![ours() standardWindowButton:NSWindowMiniaturizeButton].enabled;
          presses(off ? 0 : 10, NSWindowMiniaturizeButton, .09, NSZeroPoint, ^{ if (off) say(@"SKIP minimise clicks: macOS has the button off (is another program in full screen?)"); else check(@"minimise clicks", calls, 10); calls = 0;
            presses(10, NSWindowZoomButton, .09, NSZeroPoint, ^{ check(@"zoom clicks", calls, 10); say(@"done"); _exit(0); }); }); }); }); }); });
}

__attribute__((constructor)) static void start(void) {
  unsetenv("DYLD_INSERT_LIBRARIES");
  for (NSString *a in NSProcessInfo.processInfo.arguments) if ([a hasPrefix:@"--type"]) return;
  const char *file = getenv("BUTTONS_OUT"), *how = getenv("BUTTONS_HOW");
  if (!file || !how) return;
  strlcpy(out, file, sizeof out);
  how = strdup(how);
  say([NSString stringWithFormat:@"pid %d", getpid()]);
  later(6, ^{
    [NSProcessInfo.processInfo beginActivityWithOptions:NSActivityUserInitiated | NSActivityLatencyCritical reason:@"clicks"];
    method_setImplementation(class_getClassMethod([NSEvent class], @selector(pressedMouseButtons)), (IMP)pressedNow);
    if (!strcmp(how, "clicks")) clicks();
    if (!strcmp(how, "close")) press(NSWindowCloseButton, .09, NSZeroPoint);
    if (!strcmp(how, "quit")) [NSApp terminate:nil];
  });
}
