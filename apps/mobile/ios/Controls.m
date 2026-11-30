#import <UIKit/UIKit.h>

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

static UIBarButtonItem *vertical(UIBarButtonItem *button) {
#if __IPHONE_OS_VERSION_MAX_ALLOWED >= 270100
    if (@available(iOS 27.1, *)) button.axisBehavior = UIBarButtonItemAxisBehaviorVerticalPreferred;
#endif
    return button;
}

static UIBarButtonItem *item(NSDictionary *entry) {
    UIBarButtonItem *button = [[UIBarButtonItem alloc] initWithPrimaryAction:action(entry)];
    button.accessibilityLabel = entry[@"label"];
    return vertical(button);
}

// GPUI recognizes taps, pans and long presses from the touches it is given,
// but not two fingers moving apart. UIKit does: each step of a pinch goes to
// Rust with its phase, the factor since the previous step and the point
// between the fingers, in the view's points. The point moving pans, so two
// fingers both zoom and move what they hold. A pinch only begins once the
// fingers spread, so two fingers that only move are a pan: its steps go as a
// pinch that does not scale, at the same point.
@interface DatalithPinch : NSObject <UIGestureRecognizerDelegate>
@property(nonatomic, weak) UIGestureRecognizer *pinch;
@property(nonatomic, weak) UIGestureRecognizer *pan;
@end
@implementation DatalithPinch {
    NSUInteger fingers;
    NSUInteger panFingers;
}
- (BOOL)gestureRecognizer:(UIGestureRecognizer *)recognizer
    shouldRecognizeSimultaneouslyWithGestureRecognizer:(UIGestureRecognizer *)other {
    return (recognizer == self.pinch && other == self.pan) || (recognizer == self.pan && other == self.pinch);
}
- (void)panned:(UIPanGestureRecognizer *)pan {
    NSString *phase;
    switch (pan.state) {
        case UIGestureRecognizerStateBegan: phase = @"began"; break;
        case UIGestureRecognizerStateChanged: phase = @"changed"; break;
        case UIGestureRecognizerStateEnded:
        case UIGestureRecognizerStateCancelled: phase = @"ended"; break;
        default: return;
    }
    if (pan.state == UIGestureRecognizerStateChanged && pan.numberOfTouches != panFingers) phase = @"began";
    panFingers = pan.numberOfTouches;
    CGPoint center = [pan locationInView:pan.view];
    send([NSString stringWithFormat:@"pinch:%@:1:%f:%f", phase, center.x, center.y]);
}
- (void)pinched:(UIPinchGestureRecognizer *)pinch {
    NSString *phase;
    switch (pinch.state) {
        case UIGestureRecognizerStateBegan: phase = @"began"; break;
        case UIGestureRecognizerStateChanged: phase = @"changed"; break;
        case UIGestureRecognizerStateEnded:
        case UIGestureRecognizerStateCancelled: phase = @"ended"; break;
        default: return;
    }
    // Lifting or adding a finger moves the point between them: the pinch
    // restarts there instead of jumping.
    if (pinch.state == UIGestureRecognizerStateChanged && pinch.numberOfTouches != fingers) phase = @"began";
    fingers = pinch.numberOfTouches;
    CGPoint center = [pinch locationInView:pinch.view];
    send([NSString stringWithFormat:@"pinch:%@:%f:%f:%f", phase, pinch.scale, center.x, center.y]);
    pinch.scale = 1;
}
@end
static DatalithPinch *pinchTarget;

@interface DatalithNavigation : UINavigationController
@end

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
        dispatch_async(dispatch_get_main_queue(), ^{ send(@"layout"); });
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
    id title = model[@"title"];
    controller.navigationItem.title = [title isKindOfClass:NSString.class] ? title : nil;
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
    // The top bar names the document and holds its primary action (Edit or
    // Done); Back, Forward and the commands sit in the bottom toolbar, within
    // thumb reach, at every width. On the iPhone Duo the system moves both
    // bars into its vertical bar. Regular (iPad), the top bar stays in place
    // so the panes never jump.
    BOOL regular = [model[@"regular"] boolValue];
    id primary = model[@"primary"];
    controller.navigationItem.rightBarButtonItems =
        [primary isKindOfClass:NSDictionary.class] ? @[item(primary)] : @[];
    NSMutableArray *commands = [NSMutableArray array];
    // Beside the browser, a document offers to hide it, next to the arrows.
    id sidebar = model[@"sidebar"];
    if ([sidebar isKindOfClass:NSDictionary.class]) [commands addObject:item(sidebar)];
    // On a screen that shows the vault, Back and Forward always keep their
    // place, disabled while they lead nowhere, so the bar never shifts. A page
    // or a form has Back alone, which leaves it.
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
    NSUInteger leading = commands.count;
    // Every command of the screen is its own button: there is no overflow.
    NSArray *entries = model[@"actions"];
    if ([entries isKindOfClass:NSArray.class]) {
        for (NSDictionary *entry in entries) {
            UIBarButtonItem *button = item(entry);
            if ([entry[@"destructive"] boolValue]) button.tintColor = UIColor.systemRedColor;
            [commands addObject:button];
        }
    }
    // A page or a form (Settings and its pages) has no bottom bar: its Back
    // is the native one, in the top bar's leading corner, as in iOS Settings.
    if (![model[@"browsing"] boolValue]) {
        controller.navigationItem.leftBarButtonItems = commands;
        controller.toolbarItems = @[];
        [navigation setToolbarHidden:YES animated:NO];
        [navigation setNavigationBarHidden:NO animated:NO];
        return;
    }
    controller.navigationItem.leftBarButtonItems = @[];
    // The toggle, Back and Forward keep the leading corner; the commands
    // share the trailing one.
    BOOL any = commands.count > 0;
    [commands insertObject:[UIBarButtonItem flexibleSpaceItem] atIndex:leading];
    controller.toolbarItems = commands;
    // The keyboard would cover the toolbar, so it steps aside while the
    // keyboard is up and returns as soon as the keyboard is put away.
    [navigation setToolbarHidden:[model[@"keyboard"] boolValue] || !any animated:NO];
    [navigation setNavigationBarHidden:!(regular || controller.navigationItem.rightBarButtonItems.count
        || controller.navigationItem.title) animated:NO];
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
void datalith_install_controls(void *pointer) {
    UIView *view = (__bridge UIView *)pointer;
    dispatch_async(dispatch_get_main_queue(), ^{
        UIWindow *window = view.window;
        UIViewController *content = window.rootViewController;
        if (!content || surface) return;
        window.rootViewController = nil;
        content.edgesForExtendedLayout = UIRectEdgeNone;
        UINavigationController *navigation = [[DatalithNavigation alloc] initWithRootViewController:content];
        surface = content;
        window.rootViewController = navigation;
        removeShortcutBar(view);
        pinchTarget = [DatalithPinch new];
        UIPinchGestureRecognizer *pinch = [[UIPinchGestureRecognizer alloc] initWithTarget:pinchTarget
            action:@selector(pinched:)];
        // Once two fingers pinch, GPUI's touches are cancelled, so a finger
        // that started a pan or a drag lets go. A lifted finger reaches GPUI
        // at once: taps are not held back while the pinch might begin.
        pinch.cancelsTouchesInView = YES;
        pinch.delaysTouchesEnded = NO;
        pinch.delegate = pinchTarget;
        pinchTarget.pinch = pinch;
        [view addGestureRecognizer:pinch];
        UIPanGestureRecognizer *pan = [[UIPanGestureRecognizer alloc] initWithTarget:pinchTarget
            action:@selector(panned:)];
        pan.minimumNumberOfTouches = 2;
        pan.maximumNumberOfTouches = 2;
        pan.cancelsTouchesInView = YES;
        pan.delaysTouchesEnded = NO;
        pan.delegate = pinchTarget;
        pinchTarget.pan = pan;
        [view addGestureRecognizer:pan];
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

extern void datalith_chose(int32_t index);
@interface DatalithChoices : UITableViewController <UIAdaptivePresentationControllerDelegate>
@property(nonatomic, copy) NSArray<NSString *> *options;
@property(nonatomic) NSInteger selected;
@end
@implementation DatalithChoices
- (NSInteger)tableView:(UITableView *)table numberOfRowsInSection:(NSInteger)section { return self.options.count; }
- (UITableViewCell *)tableView:(UITableView *)table cellForRowAtIndexPath:(NSIndexPath *)index {
    UITableViewCell *cell = [table dequeueReusableCellWithIdentifier:@"choice"];
    if (!cell) cell = [[UITableViewCell alloc] initWithStyle:UITableViewCellStyleDefault reuseIdentifier:@"choice"];
    cell.textLabel.text = self.options[index.row];
    cell.accessoryType = index.row == self.selected ? UITableViewCellAccessoryCheckmark : UITableViewCellAccessoryNone;
    return cell;
}
- (void)finish:(NSInteger)result {
    [self dismissViewControllerAnimated:YES completion:^{ datalith_chose((int32_t)result); }];
}
- (void)cancel { [self finish:-1]; }
- (void)presentationControllerDidDismiss:(UIPresentationController *)presentationController { datalith_chose(-1); }
- (void)tableView:(UITableView *)table didSelectRowAtIndexPath:(NSIndexPath *)index { [self finish:index.row]; }
@end

void datalith_choose(const char *title, const char *json, int32_t selected) {
    NSString *heading = [NSString stringWithUTF8String:title];
    NSData *data = [[NSString stringWithUTF8String:json] dataUsingEncoding:NSUTF8StringEncoding];
    NSArray *options = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
    dispatch_async(dispatch_get_main_queue(), ^{
        if (!surface || surface.presentedViewController) { datalith_chose(-1); return; }
        DatalithChoices *choices = [[DatalithChoices alloc] initWithStyle:UITableViewStyleInsetGrouped];
        choices.options = options;
        choices.selected = selected;
        choices.title = heading;
        choices.navigationItem.leftBarButtonItem = [[UIBarButtonItem alloc] initWithBarButtonSystemItem:UIBarButtonSystemItemCancel target:choices action:@selector(cancel)];
        UINavigationController *sheet = [[UINavigationController alloc] initWithRootViewController:choices];
        sheet.presentationController.delegate = choices;
        [surface presentViewController:sheet animated:YES completion:nil];
    });
}

// Commands on one object: a bottom action sheet on iPhone, a popover
// anchored at the touch on iPad. Destructive commands keep UIKit's destructive style.
// A non-empty message (a file's age and size) is set under the title.
void datalith_actions(const char *title, const char *message, const char *json, double x, double y) {
    NSString *heading = [NSString stringWithUTF8String:title];
    NSString *detail = [NSString stringWithUTF8String:message];
    if (detail.length == 0) detail = nil;
    NSData *data = [[NSString stringWithUTF8String:json] dataUsingEncoding:NSUTF8StringEncoding];
    NSArray *entries = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
    dispatch_async(dispatch_get_main_queue(), ^{
        if (!surface || surface.presentedViewController || ![entries isKindOfClass:NSArray.class]) {
            datalith_chose(-1);
            return;
        }
        UIAlertController *sheet = [UIAlertController alertControllerWithTitle:heading message:detail
            preferredStyle:UIAlertControllerStyleActionSheet];
        [entries enumerateObjectsUsingBlock:^(NSDictionary *entry, NSUInteger index, BOOL *stop) {
            UIAlertActionStyle style = [entry[@"destructive"] boolValue] ? UIAlertActionStyleDestructive : UIAlertActionStyleDefault;
            UIAlertAction *choice = [UIAlertAction actionWithTitle:entry[@"label"] style:style
                handler:^(UIAlertAction *a) { datalith_chose((int32_t)index); }];
            [sheet addAction:choice];
        }];
        [sheet addAction:[UIAlertAction actionWithTitle:@"Cancel" style:UIAlertActionStyleCancel
            handler:^(UIAlertAction *a) { datalith_chose(-1); }]];
        // On a phone the sheet rises from the bottom edge, within the
        // thumb's reach and the width of the screen at any text size:
        // without an anchor UIKit centers it, anchored at the finger it
        // floats over the rows.
        BOOL phone = surface.traitCollection.horizontalSizeClass == UIUserInterfaceSizeClassCompact;
        UIPopoverPresentationController *popover = sheet.popoverPresentationController;
        if (popover) {
            popover.sourceView = surface.view;
            CGRect bounds = surface.view.bounds;
            CGFloat bottom = bounds.size.height - surface.view.safeAreaInsets.bottom;
            popover.sourceRect = phone ? CGRectMake(bounds.size.width / 2, bottom, 1, 1)
                                       : CGRectMake(x, y, 1, 1);
            if (phone) popover.permittedArrowDirections = UIPopoverArrowDirectionDown;
        }
        [surface presentViewController:sheet animated:YES completion:nil];
    });
}
