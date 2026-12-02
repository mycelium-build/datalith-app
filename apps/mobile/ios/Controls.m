#import <UIKit/UIKit.h>
#import <UIKit/UIGestureRecognizerSubclass.h>

// Rust sends a ScreenControls model as JSON (see workspace/controls.rs) and
// receives stable command ids back. Labels are display text only.
extern void datalith_mobile_command(const char *identifier);
static __weak UIViewController *surface;
static NSDictionary *controls;
static NSString *appliedControls;
static uint32_t backgroundRGBA;
static BOOL darkTheme;
// UIHingeStatus of the display the app is on: 0 when there is no hinge.
static NSInteger hingeStatus;

static void send(NSString *identifier) { datalith_mobile_command(identifier.UTF8String); }

static UIAction *action(NSDictionary *entry) {
    NSString *identifier = entry[@"id"];
    UIAction *command = [UIAction actionWithTitle:entry[@"label"] image:[UIImage systemImageNamed:entry[@"symbol"]]
        identifier:nil handler:^(__kindof UIAction *sender) { send(identifier); }];
    if ([entry[@"destructive"] boolValue]) command.attributes = UIMenuElementAttributesDestructive;
    return command;
}

static UIBarButtonItem *item(NSDictionary *entry) {
    UIBarButtonItem *button = [[UIBarButtonItem alloc] initWithPrimaryAction:action(entry)];
    button.accessibilityLabel = entry[@"label"];
    return button;
}

extern UIImage *datalith_pixel_image(id icon, CGFloat points);
static UIToolbar *contentBar;
static UIBarButtonItem *shareItem;
static UIStackView *sidebarBar;
static NSArray *appliedFileActions;
static NSDictionary *sidebarIcons;

// UIButton cancels its primary action when the hold is recognized. VoiceOver
// offers the same sheet as a custom action on New note.
@interface DatalithFileTypes : NSObject
@end
@implementation DatalithFileTypes
- (void)held:(UILongPressGestureRecognizer *)gesture {
    if (gesture.state == UIGestureRecognizerStateBegan) send(@"new-file-types");
}
@end
static DatalithFileTypes *fileTypes;

static void applySidebar(NSArray *entries) {
    if (!entries || [entries isEqual:appliedFileActions]) return;
    appliedFileActions = entries;
    if (!sidebarBar.arrangedSubviews.count) {
        for (NSDictionary *entry in entries) {
            NSString *identifier = entry[@"id"];
            UIButton *button = [UIButton buttonWithType:UIButtonTypeSystem];
            [button setImage:datalith_pixel_image(sidebarIcons[identifier], 16)
                forState:UIControlStateNormal];
            button.tintColor = UIColor.secondaryLabelColor;
            button.accessibilityLabel = entry[@"label"];
            button.accessibilityIdentifier = identifier;
            [button addAction:[UIAction actionWithHandler:^(__kindof UIAction *a) { send(identifier); }]
                forControlEvents:UIControlEventPrimaryActionTriggered];
            if ([identifier isEqualToString:@"new-note"]) {
                fileTypes = [DatalithFileTypes new];
                [button addGestureRecognizer:[[UILongPressGestureRecognizer alloc]
                    initWithTarget:fileTypes action:@selector(held:)]];
                button.accessibilityCustomActions = @[[[UIAccessibilityCustomAction alloc]
                    initWithName:@"More file types" actionHandler:^BOOL(UIAccessibilityCustomAction *a) {
                        send(@"new-file-types"); return YES;
                    }]];
            }
            [sidebarBar addArrangedSubview:button];
        }
    }
    [entries enumerateObjectsUsingBlock:^(NSDictionary *entry, NSUInteger i, BOOL *stop) {
        UIButton *button = (UIButton *)sidebarBar.arrangedSubviews[i];
        button.enabled = [entry[@"enabled"] boolValue];
    }];
}

// These slots are in GPUI view points, already inside its unobstructed
// bounds. The pane split, including the position of the hinge, lives in Rust.
typedef struct { float x, y, width, height; } DatalithBarFrame;
static void place(UIView *bar, DatalithBarFrame slot) {
    CGRect frame = CGRectMake(slot.x, slot.y, slot.width, slot.height);
    if (!CGRectIsEmpty(frame) && !CGRectEqualToRect(bar.frame, frame)) bar.frame = frame;
    bar.hidden = CGRectIsEmpty(frame);
}

void datalith_place_toolbars(DatalithBarFrame sidebar, DatalithBarFrame content) {
    place(sidebarBar, sidebar);
    place(contentBar, content);
}

// Claim both contacts as soon as the second finger lands. Waiting for
// UIKit's pan or pinch threshold gives GPUI time to start a drawer swipe.
// One recognizer owns the centroid and spread for the whole gesture.
// GPUI implements UIView’s gestureRecognizerShouldBegin: as its edge-back
// delegate. UIKit calls it synchronously for this recognizer as well.
static bool startingPinch;
bool datalith_starting_pinch(void) { return startingPinch; }

@interface DatalithPinch : UIGestureRecognizer
@end
@implementation DatalithPinch {
    NSMutableArray<UITouch *> *contacts;
    CGFloat previousDistance;
    CGPoint center;
    BOOL trackingPair;
}
- (CGFloat)measurePair {
    CGPoint a = [contacts[0] locationInView:self.view];
    CGPoint b = [contacts[1] locationInView:self.view];
    center = CGPointMake((a.x + b.x) / 2, (a.y + b.y) / 2);
    return hypot(a.x - b.x, a.y - b.y);
}
- (void)report:(NSString *)phase scale:(CGFloat)scale {
    send([NSString stringWithFormat:@"pinch:%@:%f:%f:%f", phase, scale, center.x, center.y]);
}
- (void)touchesBegan:(NSSet<UITouch *> *)touches withEvent:(UIEvent *)event {
    if (!contacts) contacts = [NSMutableArray array];
    for (UITouch *touch in touches) {
        if (touch.view == surface.view) [contacts addObject:touch];
        else [self ignoreTouch:touch forEvent:event];
    }
    if (self.state == UIGestureRecognizerStatePossible && contacts.count >= 2) {
        previousDistance = [self measurePair];
        trackingPair = YES;
        startingPinch = true;
        self.state = UIGestureRecognizerStateBegan;
        startingPinch = false;
        [self report:@"began" scale:1];
    }
}
- (void)touchesMoved:(NSSet<UITouch *> *)touches withEvent:(UIEvent *)event {
    if (!trackingPair) return;
    CGFloat distance = [self measurePair];
    CGFloat scale = previousDistance >= 1 && distance >= 1 ? distance / previousDistance : 1;
    previousDistance = distance;
    self.state = UIGestureRecognizerStateChanged;
    [self report:@"changed" scale:scale];
}
- (void)finish:(NSSet<UITouch *> *)touches cancelled:(BOOL)cancelled {
    if (trackingPair && ([touches containsObject:contacts[0]] || [touches containsObject:contacts[1]])) {
        trackingPair = NO;
        [self report:cancelled ? @"cancelled" : @"ended" scale:1];
    }
    [contacts removeObjectsInArray:touches.allObjects];
    // Keep ownership of any remaining finger until it lifts.
    if (!contacts.count) {
        self.state = self.state == UIGestureRecognizerStatePossible ? UIGestureRecognizerStateFailed :
            (cancelled ? UIGestureRecognizerStateCancelled : UIGestureRecognizerStateEnded);
    }
}
- (void)touchesEnded:(NSSet<UITouch *> *)touches withEvent:(UIEvent *)event {
    [self finish:touches cancelled:NO];
}
- (void)touchesCancelled:(NSSet<UITouch *> *)touches withEvent:(UIEvent *)event {
    [self finish:touches cancelled:YES];
}
- (void)reset {
    if (trackingPair) [self report:@"cancelled" scale:1];
    [contacts removeAllObjects];
    trackingPair = NO;
    [super reset];
}
@end

// GPUI times a touch when it reaches it, once a frame and late when a frame
// runs long, so the speed a flick lifted at came out uneven. This recognizer
// never recognizes anything: it hands Rust each sample of each touch, the
// coalesced ones included, with the time the screen took it, before GPUI
// sees the touch.
extern void datalith_touch(uint64_t finger, int32_t phase, float x, float y, double seconds);
@interface DatalithTouchClock : UIGestureRecognizer
@end
@implementation DatalithTouchClock {
    NSMutableSet<UITouch *> *down;
}
- (void)report:(NSSet<UITouch *> *)touches event:(UIEvent *)event phase:(int32_t)phase {
    if (!down) down = [NSMutableSet set];
    for (UITouch *touch in touches) {
        NSArray<UITouch *> *samples = phase == 1 ? [event coalescedTouchesForTouch:touch] : nil;
        for (UITouch *sample in samples.count ? samples : @[touch]) {
            CGPoint at = [sample locationInView:self.view];
            datalith_touch((uint64_t)(uintptr_t)(__bridge void *)touch, phase, at.x, at.y, sample.timestamp);
        }
        if (phase == 0) [down addObject:touch]; else if (phase >= 2) [down removeObject:touch];
    }
    if (phase >= 2 && down.count == 0) self.state = UIGestureRecognizerStateFailed;
}
- (void)touchesBegan:(NSSet<UITouch *> *)touches withEvent:(UIEvent *)event {
    [self report:touches event:event phase:0];
}
- (void)touchesMoved:(NSSet<UITouch *> *)touches withEvent:(UIEvent *)event {
    [self report:touches event:event phase:1];
}
- (void)touchesEnded:(NSSet<UITouch *> *)touches withEvent:(UIEvent *)event {
    [self report:touches event:event phase:2];
}
- (void)touchesCancelled:(NSSet<UITouch *> *)touches withEvent:(UIEvent *)event {
    [self report:touches event:event phase:3];
}
// Another recognizer may take the touches: those it took end here.
- (void)reset {
    [super reset];
    for (UITouch *touch in down) datalith_touch((uint64_t)(uintptr_t)(__bridge void *)touch, 3, 0, 0, 0);
    [down removeAllObjects];
}
- (BOOL)canPreventGestureRecognizer:(UIGestureRecognizer *)other { return NO; }
- (BOOL)canBePreventedByGestureRecognizer:(UIGestureRecognizer *)other { return NO; }
@end

@interface DatalithNavigation : UINavigationController
@end

static void updateNavigationBarVisibility(UINavigationController *navigation) {
    if (!controls) return;
    UIViewController *controller = navigation.topViewController;
    UIWindow *window = controller.view.window;
    UIWindowScene *scene = window.windowScene;
    BOOL windowedPad = scene && scene.traitCollection.userInterfaceIdiom == UIUserInterfaceIdiomPad
        && !CGSizeEqualToSize(scene.coordinateSpace.bounds.size, scene.screen.bounds.size);
    BOOL browsing = [controls[@"browsing"] boolValue];
    BOOL drawer = browsing && ![controls[@"arrows"] boolValue];
    BOOL empty = !controller.navigationItem.rightBarButtonItems.count && !controller.navigationItem.title;
    // UIKit lays out the window buttons in its own bar. Keep that row above
    // the drawer header when an iPad window floats over the desktop.
    BOOL hide = (drawer || (browsing && ![controls[@"regular"] boolValue] && empty))
        && !(drawer && windowedPad);
    if (navigation.navigationBarHidden != hide) [navigation setNavigationBarHidden:hide animated:NO];
}

@implementation DatalithNavigation {
    CGRect previousBounds;
    UIEdgeInsets previousInsets;
}

// The clock and battery contrast with the app's theme on every screen, with
// or without a top bar; the GPUI surface does not choose the style itself.
- (UIViewController *)childViewControllerForStatusBarStyle { return nil; }
- (UIStatusBarStyle)preferredStatusBarStyle {
    return darkTheme ? UIStatusBarStyleLightContent : UIStatusBarStyleDarkContent;
}

- (void)viewDidLayoutSubviews {
    [super viewDidLayoutSubviews];
    UIView *view = self.topViewController.view;
    if (!CGRectEqualToRect(previousBounds, view.bounds) ||
        !UIEdgeInsetsEqualToEdgeInsets(previousInsets, view.safeAreaInsets)) {
        previousBounds = view.bounds;
        previousInsets = view.safeAreaInsets;
        dispatch_async(dispatch_get_main_queue(), ^{
            updateNavigationBarVisibility(self);
            send(@"layout");
        });
    }
}
@end

static void applyControls(void) {
    UIViewController *controller = surface;
    if (!controller) return;
    CGFloat red = ((backgroundRGBA >> 24) & 255) / 255.0;
    CGFloat green = ((backgroundRGBA >> 16) & 255) / 255.0;
    CGFloat blue = ((backgroundRGBA >> 8) & 255) / 255.0;
    UIColor *color = [UIColor colorWithRed:red green:green blue:blue alpha:1];
    UINavigationController *navigation = controller.navigationController;
    sidebarBar.backgroundColor = color;
    navigation.view.backgroundColor = color;
    navigation.view.window.backgroundColor = color;
    navigation.navigationBar.backgroundColor = color;
    // Native bars, menus and the status bar follow the app's theme, not the
    // system's: a dark theme keeps a light clock even when the device is light.
    BOOL dark = 0.2126 * red + 0.7152 * green + 0.0722 * blue < 0.5;
    navigation.view.window.overrideUserInterfaceStyle = dark ? UIUserInterfaceStyleDark : UIUserInterfaceStyleLight;
    if (dark != darkTheme) {
        darkTheme = dark;
        [navigation setNeedsStatusBarAppearanceUpdate];
    }
    NSDictionary *model = controls;
    BOOL drawer = [model[@"browsing"] boolValue] && ![model[@"arrows"] boolValue];
    id title = model[@"title"];
    controller.navigationItem.title = !drawer && [title isKindOfClass:NSString.class] ? title : nil;
    // Every title is set in the headings font, as a folder's is in GPUI. The
    // bundled pixel font is registered through UIAppFonts; a family UIKit
    // does not know leaves the system font.
    NSString *family = model[@"title_font"];
    UIFont *font = nil;
    if ([family isKindOfClass:NSString.class] && family.length) {
        UIFontDescriptor *descriptor = [UIFontDescriptor
            fontDescriptorWithFontAttributes:@{UIFontDescriptorFamilyAttribute: family}];
        font = [UIFont fontWithDescriptor:descriptor size:20];
        if (![font.familyName isEqualToString:family]) font = nil;
    }
    navigation.navigationBar.titleTextAttributes = font ? @{NSFontAttributeName:
        [[UIFontMetrics metricsForTextStyle:UIFontTextStyleHeadline] scaledFontForFont:font]} : nil;
    id primary = model[@"primary"];
    controller.navigationItem.rightBarButtonItems =
        !drawer && [primary isKindOfClass:NSDictionary.class] ? @[item(primary)] : @[];
    applySidebar(model[@"file_actions"]);
    NSMutableArray *commands = [NSMutableArray array];
    BOOL arrows = [model[@"arrows"] boolValue];
    BOOL back = [model[@"back"] boolValue];
    BOOL forward = [model[@"forward"] boolValue];
    if (arrows || back) {
        UIBarButtonItem *button = item(@{@"id": @"back", @"label": @"Back", @"symbol": @"chevron.backward"});
        button.enabled = back;
        [commands addObject:button];
    }
    if (arrows) {
        UIBarButtonItem *button = item(@{@"id": @"forward", @"label": @"Forward", @"symbol": @"chevron.forward"});
        button.enabled = forward;
        [commands addObject:button];
    }
    id sidebar = model[@"sidebar"];
    if ([sidebar isKindOfClass:NSDictionary.class]) [commands addObject:item(sidebar)];
    NSUInteger leading = commands.count;
    shareItem = nil;
    // Every command of the screen is its own button: there is no overflow.
    NSArray *entries = model[@"actions"];
    if ([entries isKindOfClass:NSArray.class]) {
        for (NSDictionary *entry in entries) {
            UIBarButtonItem *button = item(entry);
            if ([entry[@"id"] isEqualToString:@"share"]) shareItem = button;
            if ([entry[@"destructive"] boolValue]) button.tintColor = UIColor.systemRedColor;
            [commands addObject:button];
        }
    }
    BOOL browsing = [model[@"browsing"] boolValue];
    controller.navigationItem.leftBarButtonItems = browsing ? @[] : commands;
    if (browsing) [commands insertObject:[UIBarButtonItem flexibleSpaceItem] atIndex:leading];
    contentBar.items = browsing ? commands : @[];
    updateNavigationBarVisibility(navigation);
}

// The keyboard bar is the app's: the system's shortcut bar (undo, redo and
// paste beside an iPad keyboard) would stack a second bar on it.
static void removeShortcutBar(UIView *view) {
    for (UIView *child in view.subviews) {
        if (![child conformsToProtocol:@protocol(UITextInput)]) continue;
        child.inputAssistantItem.leadingBarButtonGroups = @[];
        child.inputAssistantItem.trailingBarButtonGroups = @[];
    }
}

// Keep the GPUI controller and text input view together. UIKit places only
// the navigation controls and adjusts the surface's safe area on display changes.
void datalith_install_controls(void *pointer, uint32_t background, const char *icons) {
    UIView *view = (__bridge UIView *)pointer;
    sidebarIcons = [NSJSONSerialization JSONObjectWithData:
        [[NSString stringWithUTF8String:icons] dataUsingEncoding:NSUTF8StringEncoding] options:0 error:nil];
    // Until the first frame is drawn, the view shows the theme's background
    // in place of black, as the launch screen did.
    backgroundRGBA = background;
    view.backgroundColor = [UIColor colorWithRed:((background >> 24) & 255) / 255.0
        green:((background >> 16) & 255) / 255.0 blue:((background >> 8) & 255) / 255.0 alpha:1];
    view.window.backgroundColor = view.backgroundColor;
    dispatch_async(dispatch_get_main_queue(), ^{
        UIWindow *window = view.window;
        UIViewController *content = window.rootViewController;
        if (!content || surface) return;
        // GPUI creates its window with the display bounds. A scene can
        // already be narrower when the app launches in a floating window.
        UIWindowScene *scene = window.windowScene;
        if (scene && scene.traitCollection.userInterfaceIdiom == UIUserInterfaceIdiomPad)
            window.frame = scene.coordinateSpace.bounds;
        window.rootViewController = nil;
        content.edgesForExtendedLayout = UIRectEdgeNone;
        UINavigationController *navigation = [[DatalithNavigation alloc] initWithRootViewController:content];
        surface = content;
        window.rootViewController = navigation;
        contentBar = [UIToolbar new];
        contentBar.hidden = YES;
        [view addSubview:contentBar];
        sidebarBar = [UIStackView new];
        sidebarBar.axis = UILayoutConstraintAxisHorizontal;
        sidebarBar.distribution = UIStackViewDistributionFillEqually;
        sidebarBar.hidden = YES;
        UIView *hairline = [UIView new];
        hairline.backgroundColor = UIColor.separatorColor;
        hairline.userInteractionEnabled = NO;
        hairline.translatesAutoresizingMaskIntoConstraints = NO;
        [sidebarBar addSubview:hairline];
        [NSLayoutConstraint activateConstraints:@[
            [hairline.leadingAnchor constraintEqualToAnchor:sidebarBar.leadingAnchor],
            [hairline.trailingAnchor constraintEqualToAnchor:sidebarBar.trailingAnchor],
            [hairline.topAnchor constraintEqualToAnchor:sidebarBar.topAnchor],
            [hairline.heightAnchor constraintEqualToConstant:1 / window.screen.scale]
        ]];
        [view addSubview:sidebarBar];
        removeShortcutBar(view);
        DatalithTouchClock *clock = [DatalithTouchClock new];
        clock.cancelsTouchesInView = NO;
        clock.delaysTouchesEnded = NO;
        [view addGestureRecognizer:clock];
        DatalithPinch *pinch = [DatalithPinch new];
        pinch.cancelsTouchesInView = YES;
        pinch.delaysTouchesBegan = NO;
        pinch.delaysTouchesEnded = NO;
        [view addGestureRecognizer:pinch];
#if __IPHONE_OS_VERSION_MAX_ALLOWED >= 270100
        // A foldable reports its hinge to an interaction on a view. The layout
        // follows the status only: half open, nothing is laid across the fold.
        if (@available(iOS 27.1, *)) {
            [content.view addInteraction:[[UIHingeInteraction alloc]
                initWithUpdateHandler:^(UIHingeInteraction *interaction, UIHingeInteractionUpdate *update) {
                    NSInteger status = update.hinge ? update.hinge.status : 0;
                    if (status == hingeStatus) return;
                    hingeStatus = status;
                    send(@"layout");
                }]];
        }
#endif
        [[NSNotificationCenter defaultCenter] addObserverForName:UIContentSizeCategoryDidChangeNotification
            object:nil queue:NSOperationQueue.mainQueue usingBlock:^(NSNotification *note) { send(@"text-size"); }];
        [[NSNotificationCenter defaultCenter] addObserverForName:UIAccessibilityReduceMotionStatusDidChangeNotification
            object:nil queue:NSOperationQueue.mainQueue usingBlock:^(NSNotification *note) { send(@"reduce-motion"); }];
        // The window follows the app's theme, so only its scene still says
        // when the system turns light or dark.
        [window.windowScene registerForTraitChanges:@[UITraitUserInterfaceStyle.class]
            withHandler:^(id<UITraitEnvironment> env, UITraitCollection *previous) { send(@"appearance"); }];
        applyControls();
    });
}

void datalith_set_controls_json(const char *json, uint32_t background) {
    NSString *text = [NSString stringWithUTF8String:json];
    if (background == backgroundRGBA && [text isEqualToString:appliedControls]) return;
    NSDictionary *model = [NSJSONSerialization JSONObjectWithData:[text dataUsingEncoding:NSUTF8StringEncoding]
        options:0 error:nil];
    if (![model isKindOfClass:NSDictionary.class]) return;
    appliedControls = text;
    backgroundRGBA = background;
    dispatch_async(dispatch_get_main_queue(), ^{
        controls = model;
        applyControls();
    });
}

UIViewController *datalith_presenter(void) { return surface; }

UIToolbar *datalith_visible_content_bar(void) { return contentBar.hidden ? nil : contentBar; }

int32_t datalith_hinge_status(void) { return (int32_t)hingeStatus; }

// Where the fold lies in the GPUI view. UIKit gives the hinge's status and
// angle but no geometry: the fold of the display is taken to cross the
// middle of the window, which starts above the view when a bar sits on top.
void datalith_fold_center(float *x, float *y) {
    UIView *view = surface.view;
    UIWindow *window = view.window;
    if (!window) { *x = 0; *y = 0; return; }
    CGPoint origin = [view convertPoint:CGPointZero toView:nil];
    *x = (float)(window.bounds.size.width / 2 - origin.x);
    *y = (float)(window.bounds.size.height / 2 - origin.y);
}

// The body text size the person chose in Settings › Display & Brightness ›
// Text Size (Dynamic Type): 17 pt by default.
double datalith_preferred_text_size(void) {
    return [UIFont preferredFontForTextStyle:UIFontTextStyleBody].pointSize;
}

// Whether the system is dark. The window's own appearance is the app theme's
// (see applyControls), so its scene tells what the person chose. The screen
// says it too, but late when it changes; it answers before the scene exists.
bool datalith_system_dark(void) {
    UIWindowScene *scene = surface.view.window.windowScene;
    UITraitCollection *traits = scene ? scene.traitCollection : UIScreen.mainScreen.traitCollection;
    return traits.userInterfaceStyle == UIUserInterfaceStyleDark;
}

bool datalith_share_file(const char *path, bool image) {
    UIViewController *presenter = surface;
    if (!presenter.view.window || presenter.presentedViewController) return false;
    NSURL *file = [NSURL fileURLWithPath:[NSFileManager.defaultManager
        stringWithFileSystemRepresentation:path length:strlen(path)]];
    NSMutableArray *items = [NSMutableArray arrayWithObject:file];
    if (!image) {
        NSString *text = [NSString stringWithContentsOfURL:file encoding:NSUTF8StringEncoding error:nil];
        if (text) [items addObject:text];
    }
    UIActivityViewController *sheet = [[UIActivityViewController alloc]
        initWithActivityItems:items applicationActivities:nil];
    sheet.completionWithItemsHandler = ^(UIActivityType activity, BOOL done, NSArray *returned, NSError *error) {
        [NSFileManager.defaultManager removeItemAtURL:file.URLByDeletingLastPathComponent error:nil];
    };
    UIPopoverPresentationController *popover = sheet.popoverPresentationController;
    if (shareItem) {
        popover.barButtonItem = shareItem;
    } else {
        popover.sourceView = presenter.view;
        popover.sourceRect = CGRectMake(CGRectGetMidX(presenter.view.bounds), CGRectGetMaxY(presenter.view.bounds), 1, 1);
    }
    [presenter presentViewController:sheet animated:!UIAccessibilityIsReduceMotionEnabled() completion:nil];
    return true;
}
