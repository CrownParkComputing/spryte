// SPDX-License-Identifier: LicenseRef-Spryte-Source-Available-1.0
//
// The scene delegate. winit creates its window before UIApplicationMain
// connects a scene and makes it key and visible. A window that belongs to no
// scene is never presented on iPadOS 26 and later, and the system keeps it at
// a fixed size instead: the app shows as a narrow band in the middle of the
// screen and the green zoom button does nothing.
//
// This delegate adopts the scene life cycle - which the iOS 27 SDK requires -
// hands winit's own window to the scene, and asks for the whole screen.

#import <UIKit/UIKit.h>

/// The UIWindow subclass winit allocates.
static NSString *const SpryteWinitWindowClassName = @"WinitUIWindow";

@interface SpryteSceneDelegate : UIResponder <UIWindowSceneDelegate>
@property (nonatomic, strong) UIWindow *window;
@end

@implementation SpryteSceneDelegate {
    UIWindowScene *_scene;
}

- (void)scene:(UIScene *)scene
        willConnectToSession:(UISceneSession *)session
        options:(UISceneConnectionOptions *)connectionOptions {
    if (![scene isKindOfClass:[UIWindowScene class]]) {
        return;
    }
    _scene = (UIWindowScene *)scene;
    [self adoptWinitWindow];
    // winit can create its window after the scene has connected; adopt it then.
    [[NSNotificationCenter defaultCenter] addObserver:self
                                             selector:@selector(windowDidBecomeVisible:)
                                                 name:UIWindowDidBecomeVisibleNotification
                                               object:nil];
    [self askForTheWholeScreen];
}

- (void)sceneDidDisconnect:(UIScene *)scene {
    [[NSNotificationCenter defaultCenter] removeObserver:self
                                                    name:UIWindowDidBecomeVisibleNotification
                                                  object:nil];
    _scene = nil;
}

- (void)windowDidBecomeVisible:(NSNotification *)notification {
    [self adoptWinitWindow];
}

- (void)adoptWinitWindow {
    if (_scene == nil) {
        return;
    }
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
    // `windows` is the only list that still holds a window no scene owns.
    NSArray<UIWindow *> *windows = [UIApplication sharedApplication].windows;
#pragma clang diagnostic pop
    for (UIWindow *window in windows) {
        if (window.windowScene != nil) {
            continue;
        }
        if (![NSStringFromClass([window class]) isEqualToString:SpryteWinitWindowClassName]) {
            continue;
        }
        window.windowScene = _scene;
        window.frame = _scene.coordinateSpace.bounds;
        self.window = window;
        [window makeKeyAndVisible];
    }
}

- (void)askForTheWholeScreen {
    UISceneSizeRestrictions *restrictions = _scene.sizeRestrictions;
    if (restrictions == nil) {
        // iPhone: the window is not resizable, so there is nothing to ask for.
        return;
    }
    // The longer side of the screen for both dimensions. The window can then
    // never be smaller than the screen in either orientation, and the system
    // clamps it to the screen it is on.
    CGRect screen = _scene.screen.bounds;
    CGFloat side = MAX(screen.size.width, screen.size.height);
    restrictions.minimumSize = CGSizeMake(side, side);
    restrictions.maximumSize = CGSizeMake(side, side);
}

@end
