// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//
// The scene delegate. winit creates its window before UIApplicationMain
// connects a scene and makes it key and visible. A window that belongs to no
// scene is never presented on iPadOS 26 and later, and the system keeps it at
// a fixed size instead: the app shows as a narrow band in the middle of the
// screen and the green zoom button does nothing.
//
// This delegate adopts the scene life cycle - which the iOS 27 SDK requires -
// hands winit's own window to the scene, keeps it key, and asks for a window
// as large as the screen.
//
// iPadOS 26 and later give no app the power to present itself full screen.
// UIRequiresFullScreen is deprecated, and its compatibility mode keeps a
// consistent scene size rather than filling the display. The most an app can
// do is ask for a window as large as the screen through UISceneSizeRestrictions;
// the system clamps that to the largest size windowed mode allows, and the
// person takes the window full screen with the window controls.

#import <UIKit/UIKit.h>

/// The UIWindow subclass winit allocates.
static NSString *const SpryteWinitWindowClassName = @"WinitUIWindow";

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
    // something this delegate controls, so look again shortly afterwards.
    [self adoptWinitWindowAfter:0.25];
    [self adoptWinitWindowAfter:1.5];
}

- (void)sceneWillEnterForeground:(UIScene *)scene {
    [self adoptWinitWindow];
}

- (void)sceneDidBecomeActive:(UIScene *)scene {
    [self adoptWinitWindow];
    [self askForTheWholeScreen];
    [self logGeometry:@"became active"];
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
    [self logGeometry:@"coordinate space"];
}

#pragma mark - winit's window

- (void)windowDidChange:(NSNotification *)notification {
    [self adoptWinitWindow];
}

- (void)adoptWinitWindowAfter:(NSTimeInterval)delay {
    __weak SpryteSceneDelegate *weakSelf = self;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(delay * NSEC_PER_SEC)),
                   dispatch_get_main_queue(), ^{
        [weakSelf adoptWinitWindow];
        [weakSelf logGeometry:[NSString stringWithFormat:@"after %.2f s", delay]];
    });
}

- (void)adoptWinitWindow {
    if (_scene == nil) {
        return;
    }
    NSMutableArray<UIWindow *> *candidates = [NSMutableArray arrayWithArray:_scene.windows];
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
    // `windows` is the only list that still holds a window no scene owns.
    for (UIWindow *window in [UIApplication sharedApplication].windows) {
        if (window.windowScene == nil) {
            [candidates addObject:window];
        }
    }
#pragma clang diagnostic pop
    for (UIWindow *window in candidates) {
        if (![NSStringFromClass([window class]) isEqualToString:SpryteWinitWindowClassName]) {
            continue;
        }
        if (window.windowScene == nil) {
            window.windowScene = _scene;
        } else if (window.windowScene != _scene) {
            continue;
        }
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
        NSLog(@"SpryteScene: adopted window, frame %@, hidden %d, key %d",
              NSStringFromCGRect(window.frame), window.isHidden, window.isKeyWindow);
    }
}

#pragma mark - The window's size

- (void)askForTheWholeScreen {
    UISceneSizeRestrictions *restrictions = _scene.sizeRestrictions;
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
    NSLog(@"SpryteScene: asked for a window of %@", NSStringFromCGSize(restrictions.minimumSize));
}

- (CGRect)sceneBounds {
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
    return _scene.coordinateSpace.bounds;
#pragma clang diagnostic pop
}

#pragma mark - Logging

- (void)logGeometry:(NSString *)reason {
    UIWindow *window = self.window;
    UIView *view = window.rootViewController.view;
    UISceneSizeRestrictions *restrictions = _scene.sizeRestrictions;
    NSLog(@"SpryteScene: %@ - window %@, view %@, scene %@, key %d, hidden %d, "
          @"restrictions %@ to %@",
          reason,
          window ? NSStringFromCGRect(window.frame) : @"(none)",
          view ? NSStringFromCGRect(view.frame) : @"(none)",
          NSStringFromCGRect([self sceneBounds]),
          window.isKeyWindow,
          window.isHidden,
          restrictions ? NSStringFromCGSize(restrictions.minimumSize) : @"(none)",
          restrictions ? NSStringFromCGSize(restrictions.maximumSize) : @"(none)");
}

@end
