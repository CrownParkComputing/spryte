// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//
// The scene delegate. winit creates its window itself, usually before the
// scene has connected, and makes it key and visible. A window that belongs to
// no scene - or to a scene the app no longer owns - is never drawn: the app
// shows as an empty card in the switcher, or as a black window.
//
// This delegate adopts the scene life cycle - which the iOS 27 SDK requires -
// finds winit's own window wherever UIKit has put it, hands it to the live
// scene, keeps it key, and asks for a window as large as the screen.
//
// iPadOS 26 and later give no app the power to present itself full screen.
// UIRequiresFullScreen is deprecated, and its compatibility mode keeps a
// consistent scene size rather than filling the display. The most an app can
// do is ask for a window as large as the screen through UISceneSizeRestrictions;
// the system clamps that to the largest size windowed mode allows, and the
// person takes the window full screen with the window controls.

#import <UIKit/UIKit.h>
#import <QuartzCore/QuartzCore.h>

/// The UIWindow subclass winit allocates.
static NSString *const SpryteWinitWindowClassName = @"WinitUIWindow";

static BOOL SpryteIsWinitWindow(UIWindow *window) {
    NSString *name = NSStringFromClass([window class]);
    return [name isEqualToString:SpryteWinitWindowClassName] || [name hasPrefix:@"Winit"];
}

/// Every window this delegate has seen, so one that drops out of UIKit's lists
/// can still be found. Weak, so a window that goes away is not kept alive.
static NSHashTable<UIWindow *> *SpryteSeenWindows(void) {
    static NSHashTable<UIWindow *> *table;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        table = [NSHashTable weakObjectsHashTable];
    });
    return table;
}

@interface SpryteSceneDelegate : UIResponder <UIWindowSceneDelegate>
@property (nonatomic, strong) UIWindow *window;
@end

@implementation SpryteSceneDelegate {
    UIWindowScene *_scene;
    BOOL _hasPlacedWindow;
}

#pragma mark - Scene life cycle

- (void)scene:(UIScene *)scene
        willConnectToSession:(UISceneSession *)session
        options:(UISceneConnectionOptions *)connectionOptions {
    if (![scene isKindOfClass:[UIWindowScene class]]) {
        return;
    }
    _scene = (UIWindowScene *)scene;
    NSNotificationCenter *centre = [NSNotificationCenter defaultCenter];
    // winit can create its window after the scene has connected, and its own
    // launch code moves the window again; adopt it on each of those.
    [centre addObserver:self
               selector:@selector(windowDidChange:)
                   name:UIWindowDidBecomeVisibleNotification
                 object:nil];
    [centre addObserver:self
               selector:@selector(windowDidChange:)
                   name:UIWindowDidBecomeKeyNotification
                 object:nil];
    [centre addObserver:self
               selector:@selector(windowDidChange:)
                   name:UIApplicationDidFinishLaunchingNotification
                 object:nil];
    NSLog(@"SpryteScene: will connect");
    [self adoptWinitWindow];
    [self askForTheWholeScreen];
    // The order of winit's launch code and the scene's connection is not
    // something this delegate controls, so look again afterwards.
    [self adoptWinitWindowAfter:0.25];
    [self adoptWinitWindowAfter:1.5];
    [self adoptWinitWindowAfter:4.0];
}

- (void)sceneWillEnterForeground:(UIScene *)scene {
    [self adoptWinitWindow];
}

- (void)sceneDidBecomeActive:(UIScene *)scene {
    [self adoptWinitWindow];
    [self askForTheWholeScreen];
    [self logState:@"became active"];
}

- (void)sceneDidDisconnect:(UIScene *)scene {
    [[NSNotificationCenter defaultCenter] removeObserver:self];
    _scene = nil;
    _hasPlacedWindow = NO;
}

- (void)windowScene:(UIWindowScene *)windowScene
        didUpdateCoordinateSpace:(id<UICoordinateSpace>)coordinateSpace
        interfaceOrientation:(UIInterfaceOrientation)interfaceOrientation
        traitCollection:(UITraitCollection *)traitCollection {
    [self logState:@"coordinate space"];
}

#pragma mark - winit's window

- (void)windowDidChange:(NSNotification *)notification {
    id object = notification.object;
    if ([object isKindOfClass:[UIWindow class]]) {
        [SpryteSeenWindows() addObject:object];
    }
    [self adoptWinitWindow];
}

- (void)adoptWinitWindowAfter:(NSTimeInterval)delay {
    __weak SpryteSceneDelegate *weakSelf = self;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(delay * NSEC_PER_SEC)),
                   dispatch_get_main_queue(), ^{
        [weakSelf adoptWinitWindow];
        [weakSelf logState:[NSString stringWithFormat:@"after %.2f s", delay]];
    });
}

/// The scene the app is really showing. The one handed to this delegate can be
/// a scene UIKit has already replaced, so prefer a foreground one.
- (UIWindowScene *)liveScene {
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
    UIWindowScene *first = nil;
    for (UIScene *scene in [UIApplication sharedApplication].connectedScenes) {
        if (![scene isKindOfClass:[UIWindowScene class]]) {
            continue;
        }
        UIWindowScene *candidate = (UIWindowScene *)scene;
        if (candidate.activationState == UISceneActivationStateForegroundActive) {
            return candidate;
        }
        if (first == nil) {
            first = candidate;
        }
    }
#pragma clang diagnostic pop
    return first != nil ? first : _scene;
}

/// Every window this process owns, from every list UIKit still keeps.
- (NSArray<UIWindow *> *)allWindows {
    NSMutableArray<UIWindow *> *windows = [NSMutableArray array];
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
    for (UIScene *scene in [UIApplication sharedApplication].connectedScenes) {
        if ([scene isKindOfClass:[UIWindowScene class]]) {
            [windows addObjectsFromArray:((UIWindowScene *)scene).windows];
        }
    }
    // `windows` is the only list that still holds a window no scene owns.
    [windows addObjectsFromArray:[UIApplication sharedApplication].windows];
#pragma clang diagnostic pop
    for (UIWindow *window in SpryteSeenWindows()) {
        [windows addObject:window];
    }
    return windows;
}

- (void)adoptWinitWindow {
    UIWindowScene *scene = [self liveScene];
    if (scene == nil) {
        return;
    }
    for (UIWindow *window in [self allWindows]) {
        if (!SpryteIsWinitWindow(window)) {
            continue;
        }
        UIWindowScene *owner = window.windowScene;
        if (owner != scene) {
            // A window left in a scene the app no longer owns is never drawn;
            // moving it to the live scene is the only way to show it.
            @try {
                window.windowScene = scene;
            } @catch (NSException *exception) {
                NSLog(@"SpryteScene: could not move the window: %{public}@", exception.reason);
            }
        }
        [SpryteSeenWindows() addObject:window];
        self.window = window;
        if (!_hasPlacedWindow) {
            window.frame = [self sceneBounds];
            _hasPlacedWindow = YES;
        }
        // A window in the scene that is hidden, or that is not the key window,
        // is never drawn: the app shows as an empty card in the switcher.
        if (window.isHidden || !window.isKeyWindow) {
            [window makeKeyAndVisible];
        }
        NSLog(@"SpryteScene: adopted %{public}@ in scene %{public}@ (was %{public}@), "
              @"frame %{public}@, hidden %d, key %d",
              NSStringFromClass([window class]),
              scene.session.persistentIdentifier,
              owner != nil ? owner.session.persistentIdentifier : @"(none)",
              NSStringFromCGRect(window.frame),
              window.isHidden,
              window.isKeyWindow);
    }
}

#pragma mark - The window's size

- (void)askForTheWholeScreen {
    UIWindowScene *scene = [self liveScene];
    UISceneSizeRestrictions *restrictions = scene.sizeRestrictions;
    if (restrictions == nil) {
        // iPhone: the window is not resizable, so there is nothing to ask for.
        NSLog(@"SpryteScene: no size restrictions");
        return;
    }
    // The longer side of the screen for both dimensions. The window can then
    // never be smaller than the screen in either orientation, and the system
    // clamps it to the largest window it allows.
    CGRect screen = [self sceneBounds];
    CGFloat side = MAX(screen.size.width, screen.size.height);
    restrictions.minimumSize = CGSizeMake(side, side);
    restrictions.maximumSize = CGSizeMake(side, side);
    NSLog(@"SpryteScene: asked for a window of %{public}@",
          NSStringFromCGSize(restrictions.minimumSize));
}

- (CGRect)sceneBounds {
    UIWindowScene *scene = [self liveScene];
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
    return scene.coordinateSpace.bounds;
#pragma clang diagnostic pop
}

#pragma mark - Logging

- (NSString *)describeWindow:(UIWindow *)window scene:(UIWindowScene *)scene {
    UIViewController *controller = window.rootViewController;
    UIView *view = controller.view;
    CALayer *layer = view.layer;
    NSMutableString *text = [NSMutableString string];
    [text appendFormat:@"%@ frame %@ hidden %d key %d level %.1f",
                       NSStringFromClass([window class]),
                       NSStringFromCGRect(window.frame),
                       window.isHidden,
                       window.isKeyWindow,
                       window.windowLevel];
    [text appendFormat:@" scene %@%@",
                       window.windowScene != nil
                           ? window.windowScene.session.persistentIdentifier
                           : @"(none)",
                       window.windowScene == scene ? @" (live)" : @""];
    [text appendFormat:@" controller %@ view %@ %@ layer %@",
                       controller != nil ? NSStringFromClass([controller class]) : @"(none)",
                       view != nil ? NSStringFromClass([view class]) : @"(none)",
                       view != nil ? NSStringFromCGRect(view.frame) : @"(none)",
                       layer != nil ? NSStringFromClass([layer class]) : @"(none)"];
    if ([layer isKindOfClass:[CAMetalLayer class]]) {
        [text appendFormat:@" drawable %.0fx%.0f",
                           ((CAMetalLayer *)layer).drawableSize.width,
                           ((CAMetalLayer *)layer).drawableSize.height];
    }
    return text;
}

- (void)logState:(NSString *)reason {
    UIApplication *application = [UIApplication sharedApplication];
    UIWindowScene *scene = [self liveScene];
    NSMutableString *text = [NSMutableString string];
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
    UIWindow *keyWindow = application.keyWindow;
#pragma clang diagnostic pop
    [text appendFormat:@"SpryteScene: %@ - app state %ld, scenes %lu, key window %@",
                       reason,
                       (long)application.applicationState,
                       (unsigned long)application.connectedScenes.count,
                       keyWindow != nil ? NSStringFromClass([keyWindow class]) : @"(none)"];
    [text appendFormat:@"\n  live scene %@ %@ activation %ld",
                       scene != nil ? scene.session.persistentIdentifier : @"(none)",
                       NSStringFromCGRect([self sceneBounds]),
                       (long)scene.activationState];
    for (UIWindow *window in [self allWindows]) {
        [text appendFormat:@"\n  window %@", [self describeWindow:window scene:scene]];
    }
    NSLog(@"%{public}@", text);
}

@end
