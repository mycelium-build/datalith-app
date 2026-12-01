#import <UIKit/UIKit.h>

// Native sheets, the toast, haptics and the clipboard. Rust describes each
// sheet as JSON (see workspace/sheet.rs) and gets back what was done with it:
// a row chosen (by its place across every section), a recent vault removed,
// a name submitted, or the sheet dismissed. The sheet itself is UIKit's:
// detents, grabber, drag to dismiss, the scrim and its fade.
extern UIViewController *datalith_presenter(void);
extern void datalith_sheet_event(uint64_t identifier, const char *kind, int32_t index, const char *text);
extern void datalith_toast_action(uint64_t identifier);

static void sheetEvent(uint64_t identifier, NSString *kind, NSInteger index, NSString *text) {
    datalith_sheet_event(identifier, kind.UTF8String, (int32_t)index, text.UTF8String);
}

static NSDictionary *parse(const char *json) {
    NSData *data = [[NSString stringWithUTF8String:json] dataUsingEncoding:NSUTF8StringEncoding];
    id model = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
    return [model isKindOfClass:NSDictionary.class] ? model : nil;
}

static NSString *string(id value) { return [value isKindOfClass:NSString.class] ? value : nil; }

// A Datalith pixel icon, drawn square by square at `points` tall, each pixel
// a whole number of screen pixels so its edges stay sharp. A template image:
// it takes the tint of where it sits.
UIImage *datalith_pixel_image(id icon, CGFloat points) {
    if (![icon isKindOfClass:NSDictionary.class]) return nil;
    CGFloat width = [icon[@"width"] doubleValue], height = [icon[@"height"] doubleValue];
    NSArray *pixels = icon[@"pixels"];
    if (width <= 0 || height <= 0 || ![pixels isKindOfClass:NSArray.class]) return nil;
    CGFloat scale = UIScreen.mainScreen.scale;
    CGFloat cell = MAX(1, round(points * scale / MAX(width, height))) / scale;
    UIGraphicsImageRendererFormat *format = [UIGraphicsImageRendererFormat preferredFormat];
    format.scale = scale;
    UIGraphicsImageRenderer *renderer = [[UIGraphicsImageRenderer alloc]
        initWithSize:CGSizeMake(width * cell, height * cell) format:format];
    UIImage *image = [renderer imageWithActions:^(UIGraphicsImageRendererContext *context) {
        for (NSArray *rect in pixels) {
            if (![rect isKindOfClass:NSArray.class] || rect.count < 5) continue;
            [[UIColor.blackColor colorWithAlphaComponent:[rect[4] doubleValue] / 100] setFill];
            UIRectFill(CGRectMake([rect[0] doubleValue] * cell, [rect[1] doubleValue] * cell,
                [rect[2] doubleValue] * cell, [rect[3] doubleValue] * cell));
        }
    }];
    return [image imageWithRenderingMode:UIImageRenderingModeAlwaysTemplate];
}

static UIFont *scaled(UIFontTextStyle style) { return [UIFont preferredFontForTextStyle:style]; }

@protocol DatalithSheetContent <NSObject>
@property(nonatomic) uint64_t identifier;
- (void)apply:(NSDictionary *)model;
@end

// The sheet on screen, and whether it has already answered.
static __weak UIViewController<DatalithSheetContent> *current;
static BOOL answered;

static void finish(UIViewController *controller, uint64_t identifier, NSString *kind, NSInteger index) {
    answered = YES;
    [controller dismissViewControllerAnimated:YES completion:^{ sheetEvent(identifier, kind, index, nil); }];
}

// A sheet of rows: the actions on an item, the vault switcher, the folders
// to move to.
@interface DatalithRowSheet : UITableViewController <DatalithSheetContent, UIAdaptivePresentationControllerDelegate>
@property(nonatomic) uint64_t identifier;
@property(nonatomic, copy) NSArray<NSArray<NSDictionary *> *> *sections;
@property(nonatomic, copy) NSArray<NSString *> *sectionTitles;
@end

@implementation DatalithRowSheet
- (void)apply:(NSDictionary *)model {
    NSArray *sections = model[@"sections"];
    self.sections = [sections isKindOfClass:NSArray.class] ? sections : @[];
    self.sectionTitles = model[@"section_titles"];
    NSString *title = string(model[@"title"]);
    BOOL large = [model[@"large"] boolValue];
    // A tree of folders reads as a page with a title; the actions on an item
    // as the item itself, its icon and name, above them.
    self.title = large ? title : nil;
    if (!large && title) {
        UIImageView *icon = [[UIImageView alloc] initWithImage:datalith_pixel_image(model[@"icon"], 20)];
        icon.tintColor = UIColor.secondaryLabelColor;
        [icon setContentHuggingPriority:UILayoutPriorityRequired forAxis:UILayoutConstraintAxisHorizontal];
        UILabel *name = [UILabel new];
        name.text = title;
        name.font = scaled(UIFontTextStyleHeadline);
        name.adjustsFontForContentSizeCategory = YES;
        name.numberOfLines = 0;
        UIStackView *header = [[UIStackView alloc] initWithArrangedSubviews:@[icon, name]];
        header.spacing = 10;
        header.alignment = UIStackViewAlignmentCenter;
        header.layoutMargins = UIEdgeInsetsMake(20, 24, 4, 24);
        header.layoutMarginsRelativeArrangement = YES;
        header.accessibilityTraits = UIAccessibilityTraitHeader;
        CGSize size = [header systemLayoutSizeFittingSize:CGSizeMake(self.view.bounds.size.width ?: 390, 0)
            withHorizontalFittingPriority:UILayoutPriorityRequired verticalFittingPriority:UILayoutPriorityFittingSizeLevel];
        header.frame = CGRectMake(0, 0, size.width, size.height);
        self.tableView.tableHeaderView = header;
    } else {
        self.tableView.tableHeaderView = nil;
    }
    [self.tableView reloadData];
}
- (NSDictionary *)rowAt:(NSIndexPath *)path {
    return self.sections[path.section][path.row];
}
- (NSInteger)flatIndex:(NSIndexPath *)path {
    NSInteger index = 0;
    for (NSInteger section = 0; section < path.section; section++) index += self.sections[section].count;
    return index + path.row;
}
- (NSString *)tableView:(UITableView *)table titleForHeaderInSection:(NSInteger)section {
    if (section >= self.sectionTitles.count) return nil;
    NSString *title = self.sectionTitles[section];
    return title.length ? title : nil;
}
- (NSInteger)numberOfSectionsInTableView:(UITableView *)table { return self.sections.count; }
- (NSInteger)tableView:(UITableView *)table numberOfRowsInSection:(NSInteger)section {
    return self.sections[section].count;
}
- (UITableViewCell *)tableView:(UITableView *)table cellForRowAtIndexPath:(NSIndexPath *)path {
    UITableViewCell *cell = [table dequeueReusableCellWithIdentifier:@"row"];
    if (!cell) cell = [[UITableViewCell alloc] initWithStyle:UITableViewCellStyleDefault reuseIdentifier:@"row"];
    NSDictionary *row = [self rowAt:path];
    UIListContentConfiguration *content = [cell defaultContentConfiguration];
    content.text = row[@"label"];
    content.textProperties.numberOfLines = 0;
    // The Datalith pixel icons, as the tree draws them, at the text's size.
    CGFloat glyph = [UIFontMetrics.defaultMetrics scaledValueForValue:20];
    content.image = datalith_pixel_image(row[@"icon"], glyph);
    content.imageProperties.reservedLayoutSize = CGSizeMake(glyph, glyph);
    BOOL destructive = [row[@"destructive"] boolValue];
    BOOL disabled = [row[@"disabled"] boolValue];
    // A vault whose access went stale: quieter, but a tap still asks for it.
    BOOL muted = [row[@"muted"] boolValue];
    UIColor *color = destructive ? UIColor.systemRedColor
        : disabled ? UIColor.tertiaryLabelColor : muted ? UIColor.secondaryLabelColor : UIColor.labelColor;
    content.textProperties.color = color;
    content.imageProperties.tintColor = destructive ? UIColor.systemRedColor
        : (disabled || muted) ? UIColor.tertiaryLabelColor : UIColor.secondaryLabelColor;
    cell.contentConfiguration = content;
    cell.indentationWidth = 16;
    cell.indentationLevel = [row[@"depth"] integerValue];
    cell.selectionStyle = disabled ? UITableViewCellSelectionStyleNone : UITableViewCellSelectionStyleDefault;
    cell.accessoryType = UITableViewCellAccessoryNone;
    cell.accessoryView = nil;
    // The marks at the end, a lock then a check, in pixels as on Android.
    NSArray *marks = [row[@"trailing"] isKindOfClass:NSArray.class] ? row[@"trailing"] : @[];
    if (marks.count > 0) {
        NSMutableArray *views = [NSMutableArray array];
        for (NSDictionary *mark in marks) {
            if (![mark isKindOfClass:NSDictionary.class]) continue;
            UIImageView *view = [[UIImageView alloc] initWithImage:datalith_pixel_image(mark[@"icon"], glyph * 0.8)];
            view.tintColor = [mark[@"accent"] boolValue] ? nil : UIColor.secondaryLabelColor;
            [views addObject:view];
        }
        UIStackView *stack = [[UIStackView alloc] initWithArrangedSubviews:views];
        stack.spacing = 12;
        stack.alignment = UIStackViewAlignmentCenter;
        stack.frame = CGRectMake(0, 0, [stack systemLayoutSizeFittingSize:UILayoutFittingCompressedSize].width, glyph);
        cell.accessoryView = stack;
    }
    NSMutableArray *values = [NSMutableArray array];
    if ([row[@"locked"] boolValue]) [values addObject:@"Read only"];
    if ([row[@"checked"] boolValue]) [values addObject:@"Selected"];
    if (muted) [values addObject:@"Access expired"];
    cell.accessibilityValue = values.count ? [values componentsJoinedByString:@", "] : nil;
    cell.accessibilityTraits = disabled ? UIAccessibilityTraitNotEnabled : UIAccessibilityTraitButton;
    return cell;
}
- (NSIndexPath *)tableView:(UITableView *)table willSelectRowAtIndexPath:(NSIndexPath *)path {
    return [[self rowAt:path][@"disabled"] boolValue] ? nil : path;
}
- (void)tableView:(UITableView *)table didSelectRowAtIndexPath:(NSIndexPath *)path {
    if ([[self rowAt:path][@"toggle"] boolValue]) {
        [table deselectRowAtIndexPath:path animated:YES];
        sheetEvent(self.identifier, @"toggle", [self flatIndex:path], nil);
    } else {
        finish(self, self.identifier, @"row", [self flatIndex:path]);
    }
}
- (UISwipeActionsConfiguration *)tableView:(UITableView *)table
    trailingSwipeActionsConfigurationForRowAtIndexPath:(NSIndexPath *)path {
    if (![[self rowAt:path][@"removable"] boolValue]) return nil;
    NSInteger index = [self flatIndex:path];
    uint64_t identifier = self.identifier;
    UIContextualAction *remove = [UIContextualAction contextualActionWithStyle:UIContextualActionStyleDestructive
        title:@"Remove" handler:^(UIContextualAction *action, UIView *view, void (^done)(BOOL)) {
            sheetEvent(identifier, @"remove", index, nil);
            done(YES);
        }];
    UISwipeActionsConfiguration *actions = [UISwipeActionsConfiguration configurationWithActions:@[remove]];
    actions.performsFirstActionWithFullSwipe = YES;
    return actions;
}
- (void)presentationControllerDidDismiss:(UIPresentationController *)controller {
    if (!answered) sheetEvent(self.identifier, @"dismiss", -1, nil);
}
@end

// A sheet with one name field, the keyboard up, the name selected without
// its extension. Return submits; an error stays under the field in red.
@interface DatalithNameSheet : UIViewController <DatalithSheetContent, UITextFieldDelegate, UIAdaptivePresentationControllerDelegate>
@property(nonatomic) uint64_t identifier;
@property(nonatomic, strong) UILabel *heading;
@property(nonatomic, strong) UITextField *field;
@property(nonatomic, strong) UILabel *error;
@property(nonatomic, strong) UIStackView *stack;
@property(nonatomic) NSRange selection;
@end

@implementation DatalithNameSheet
- (void)viewDidLoad {
    [super viewDidLoad];
    self.view.backgroundColor = UIColor.systemBackgroundColor;
    self.heading = [UILabel new];
    self.heading.font = scaled(UIFontTextStyleHeadline);
    self.heading.adjustsFontForContentSizeCategory = YES;
    self.heading.numberOfLines = 0;
    self.heading.accessibilityTraits = UIAccessibilityTraitHeader;
    self.field = [UITextField new];
    self.field.borderStyle = UITextBorderStyleRoundedRect;
    self.field.font = scaled(UIFontTextStyleBody);
    self.field.adjustsFontForContentSizeCategory = YES;
    self.field.returnKeyType = UIReturnKeyDone;
    self.field.autocorrectionType = UITextAutocorrectionTypeNo;
    self.field.autocapitalizationType = UITextAutocapitalizationTypeSentences;
    self.field.clearButtonMode = UITextFieldViewModeWhileEditing;
    self.field.enablesReturnKeyAutomatically = YES;
    self.field.delegate = self;
    [self.field.heightAnchor constraintGreaterThanOrEqualToConstant:44].active = YES;
    self.error = [UILabel new];
    self.error.font = scaled(UIFontTextStyleFootnote);
    self.error.adjustsFontForContentSizeCategory = YES;
    self.error.textColor = UIColor.systemRedColor;
    self.error.numberOfLines = 0;
    self.error.hidden = YES;
    self.stack = [[UIStackView alloc] initWithArrangedSubviews:@[self.heading, self.field, self.error]];
    self.stack.axis = UILayoutConstraintAxisVertical;
    self.stack.spacing = 12;
    self.stack.translatesAutoresizingMaskIntoConstraints = NO;
    [self.view addSubview:self.stack];
    UILayoutGuide *margins = self.view.layoutMarginsGuide;
    [NSLayoutConstraint activateConstraints:@[
        [self.stack.topAnchor constraintEqualToAnchor:self.view.topAnchor constant:28],
        [self.stack.leadingAnchor constraintEqualToAnchor:margins.leadingAnchor],
        [self.stack.trailingAnchor constraintEqualToAnchor:margins.trailingAnchor],
    ]];
}
- (void)apply:(NSDictionary *)model {
    [self loadViewIfNeeded];
    self.heading.text = string(model[@"title"]);
    NSDictionary *field = model[@"field"];
    if (![field isKindOfClass:NSDictionary.class]) return;
    NSString *value = string(field[@"value"]) ?: @"";
    if (![self.field.text isEqualToString:value]) self.field.text = value;
    self.field.placeholder = string(field[@"placeholder"]);
    NSArray *selection = field[@"selection"];
    if ([selection isKindOfClass:NSArray.class] && selection.count == 2) {
        NSUInteger start = [selection[0] unsignedIntegerValue], end = [selection[1] unsignedIntegerValue];
        self.selection = NSMakeRange(MIN(start, value.length), MIN(end, value.length) - MIN(start, value.length));
    }
    NSString *error = string(field[@"error"]);
    self.error.text = error;
    self.error.hidden = error.length == 0;
    if (error.length) {
        UIAccessibilityPostNotification(UIAccessibilityAnnouncementNotification, error);
        [[UINotificationFeedbackGenerator new] notificationOccurred:UINotificationFeedbackTypeError];
    }
    [self.view setNeedsLayout];
    [self.sheetPresentationController animateChanges:^{ [self.sheetPresentationController invalidateDetents]; }];
}
- (CGFloat)contentHeight {
    [self.view layoutIfNeeded];
    return CGRectGetMaxY(self.stack.frame) + 24;
}
- (void)viewWillAppear:(BOOL)animated {
    [super viewWillAppear:animated];
    [self.field becomeFirstResponder];
    [self selectName];
}
- (void)viewDidAppear:(BOOL)animated {
    [super viewDidAppear:animated];
    [self selectName];
}
- (void)selectName {
    UITextPosition *start = [self.field positionFromPosition:self.field.beginningOfDocument offset:self.selection.location];
    UITextPosition *end = [self.field positionFromPosition:start offset:self.selection.length];
    if (start && end) self.field.selectedTextRange = [self.field textRangeFromPosition:start toPosition:end];
}
- (BOOL)textFieldShouldReturn:(UITextField *)field {
    sheetEvent(self.identifier, @"submit", -1, field.text ?: @"");
    return NO;
}
- (void)presentationControllerDidDismiss:(UIPresentationController *)controller {
    if (!answered) sheetEvent(self.identifier, @"dismiss", -1, nil);
}
@end

void datalith_sheet_present(const char *json) {
    NSDictionary *model = parse(json);
    dispatch_async(dispatch_get_main_queue(), ^{
        uint64_t identifier = [model[@"id"] unsignedLongLongValue];
        UIViewController *presenter = datalith_presenter();
        if (!model || !presenter || presenter.presentedViewController) {
            sheetEvent(identifier, @"dismiss", -1, nil);
            return;
        }
        BOOL field = [model[@"field"] isKindOfClass:NSDictionary.class];
        BOOL large = [model[@"large"] boolValue];
        UIViewController<DatalithSheetContent> *content = field ? [DatalithNameSheet new]
            : [[DatalithRowSheet alloc] initWithStyle:UITableViewStyleInsetGrouped];
        content.identifier = identifier;
        [content apply:model];
        UIViewController *sheet = content;
        if (large) sheet = [[UINavigationController alloc] initWithRootViewController:content];
        sheet.modalPresentationStyle = UIModalPresentationPageSheet;
        UISheetPresentationController *presentation = sheet.sheetPresentationController;
        presentation.prefersGrabberVisible = YES;
        presentation.prefersScrollingExpandsWhenScrolledToEdge = YES;
        presentation.delegate = (id<UISheetPresentationControllerDelegate>)content;
        __weak UIViewController<DatalithSheetContent> *weak = content;
        // As tall as its rows or its field, up to the screen: a long list,
        // or rows at the largest text size, grow to full height.
        UISheetPresentationControllerDetent *fit = [UISheetPresentationControllerDetent
            customDetentWithIdentifier:@"fit" resolver:^CGFloat(id<UISheetPresentationControllerDetentResolutionContext> context) {
                UIViewController *controller = weak;
                CGFloat height = context.maximumDetentValue;
                if ([controller isKindOfClass:DatalithNameSheet.class]) {
                    height = [(DatalithNameSheet *)controller contentHeight];
                } else if ([controller isKindOfClass:DatalithRowSheet.class]) {
                    UITableView *table = ((DatalithRowSheet *)controller).tableView;
                    [table layoutIfNeeded];
                    height = table.contentSize.height + 24;
                }
                return MIN(height, context.maximumDetentValue);
            }];
        presentation.detents = large ? @[UISheetPresentationControllerDetent.largeDetent]
            : field ? @[fit] : @[fit, UISheetPresentationControllerDetent.largeDetent];
        answered = NO;
        current = content;
        [presenter presentViewController:sheet animated:YES completion:nil];
    });
}

void datalith_sheet_update(const char *json) {
    NSDictionary *model = parse(json);
    dispatch_async(dispatch_get_main_queue(), ^{
        UIViewController<DatalithSheetContent> *content = current;
        if (!model || !content || content.identifier != [model[@"id"] unsignedLongLongValue]) return;
        [content apply:model];
    });
}

void datalith_sheet_close(void) {
    dispatch_async(dispatch_get_main_queue(), ^{
        UIViewController<DatalithSheetContent> *content = current;
        if (!content) return;
        uint64_t identifier = content.identifier;
        answered = YES;
        [content.view endEditing:YES];
        [content dismissViewControllerAnimated:YES completion:^{ sheetEvent(identifier, @"dismiss", -1, nil); }];
    });
}

void datalith_haptic(int32_t kind) {
    dispatch_async(dispatch_get_main_queue(), ^{
        if (kind == 2) {
            [[UISelectionFeedbackGenerator new] selectionChanged];
        } else {
            [[[UIImpactFeedbackGenerator alloc] initWithStyle:UIImpactFeedbackStyleLight] impactOccurred];
        }
    });
}

void datalith_copy_text(const char *text) {
    NSString *value = [NSString stringWithUTF8String:text];
    dispatch_async(dispatch_get_main_queue(), ^{ UIPasteboard.generalPasteboard.string = value; });
}

// The toast: a capsule above the toolbar saying what just happened, with
// Undo when it can be undone. One at a time: a new one cross-fades over the
// last. It springs up, leaves after five seconds or a swipe down, and
// VoiceOver reads it.
@interface DatalithToast : UIView
@property(nonatomic) uint64_t identifier;
@property(nonatomic, strong) UIStackView *stack;
@property(nonatomic, strong) NSTimer *timer;
@end

static __weak DatalithToast *shownToast;

static BOOL reduceMotion(void) { return UIAccessibilityIsReduceMotionEnabled(); }

@implementation DatalithToast
- (instancetype)initWithMessage:(NSString *)message action:(NSString *)action identifier:(uint64_t)identifier {
    self = [super initWithFrame:CGRectZero];
    self.identifier = identifier;
    self.translatesAutoresizingMaskIntoConstraints = NO;
    self.layer.cornerRadius = 22;
    self.layer.cornerCurve = kCACornerCurveContinuous;
    self.layer.shadowColor = UIColor.blackColor.CGColor;
    self.layer.shadowOpacity = 0.18;
    self.layer.shadowRadius = 12;
    self.layer.shadowOffset = CGSizeMake(0, 4);
    UIVisualEffectView *glass = [[UIVisualEffectView alloc]
        initWithEffect:[UIBlurEffect effectWithStyle:UIBlurEffectStyleSystemThickMaterial]];
    glass.translatesAutoresizingMaskIntoConstraints = NO;
    glass.layer.cornerRadius = 22;
    glass.layer.cornerCurve = kCACornerCurveContinuous;
    glass.clipsToBounds = YES;
    [self addSubview:glass];
    UILabel *label = [UILabel new];
    label.text = message;
    label.font = scaled(UIFontTextStyleBody);
    label.adjustsFontForContentSizeCategory = YES;
    label.numberOfLines = 0;
    NSMutableArray *views = [NSMutableArray arrayWithObject:label];
    if (action.length) {
        UIButton *button = [UIButton buttonWithType:UIButtonTypeSystem];
        [button setTitle:action forState:UIControlStateNormal];
        button.titleLabel.font = [UIFontMetrics.defaultMetrics scaledFontForFont:
            [UIFont systemFontOfSize:17 weight:UIFontWeightSemibold]];
        button.titleLabel.adjustsFontForContentSizeCategory = YES;
        [button setContentHuggingPriority:UILayoutPriorityRequired forAxis:UILayoutConstraintAxisHorizontal];
        [button setContentCompressionResistancePriority:UILayoutPriorityRequired forAxis:UILayoutConstraintAxisHorizontal];
        [button.heightAnchor constraintGreaterThanOrEqualToConstant:44].active = YES;
        [button addTarget:self action:@selector(act) forControlEvents:UIControlEventTouchUpInside];
        [views addObject:button];
    }
    self.stack = [[UIStackView alloc] initWithArrangedSubviews:views];
    self.stack.spacing = 16;
    self.stack.translatesAutoresizingMaskIntoConstraints = NO;
    self.stack.layoutMargins = UIEdgeInsetsMake(8, 20, 8, 12);
    self.stack.layoutMarginsRelativeArrangement = YES;
    [self arrange];
    [glass.contentView addSubview:self.stack];
    [NSLayoutConstraint activateConstraints:@[
        [glass.topAnchor constraintEqualToAnchor:self.topAnchor],
        [glass.bottomAnchor constraintEqualToAnchor:self.bottomAnchor],
        [glass.leadingAnchor constraintEqualToAnchor:self.leadingAnchor],
        [glass.trailingAnchor constraintEqualToAnchor:self.trailingAnchor],
        [self.stack.topAnchor constraintEqualToAnchor:glass.contentView.topAnchor],
        [self.stack.bottomAnchor constraintEqualToAnchor:glass.contentView.bottomAnchor],
        [self.stack.leadingAnchor constraintEqualToAnchor:glass.contentView.leadingAnchor],
        [self.stack.trailingAnchor constraintEqualToAnchor:glass.contentView.trailingAnchor],
        [self.heightAnchor constraintGreaterThanOrEqualToConstant:52],
    ]];
    self.isAccessibilityElement = NO;
    [self addGestureRecognizer:[[UIPanGestureRecognizer alloc] initWithTarget:self action:@selector(dragged:)]];
    return self;
}
// At the accessibility text sizes the message takes the whole width and
// Undo goes under it, so both are always read in full.
- (void)arrange {
    BOOL large = UIContentSizeCategoryIsAccessibilityCategory(self.traitCollection.preferredContentSizeCategory);
    self.stack.axis = large ? UILayoutConstraintAxisVertical : UILayoutConstraintAxisHorizontal;
    self.stack.alignment = large ? UIStackViewAlignmentTrailing : UIStackViewAlignmentCenter;
    self.stack.arrangedSubviews.firstObject.contentMode = UIViewContentModeLeft;
    if (large) [self.stack.arrangedSubviews.firstObject.widthAnchor constraintEqualToAnchor:self.stack.layoutMarginsGuide.widthAnchor].active = YES;
}
- (void)act {
    datalith_toast_action(self.identifier);
    [self leave:0];
}
- (void)dragged:(UIPanGestureRecognizer *)pan {
    CGFloat y = MAX(0, [pan translationInView:self.superview].y);
    switch (pan.state) {
        case UIGestureRecognizerStateChanged:
            self.transform = CGAffineTransformMakeTranslation(0, y);
            [self.timer invalidate];
            break;
        case UIGestureRecognizerStateEnded:
        case UIGestureRecognizerStateCancelled: {
            CGFloat velocity = [pan velocityInView:self.superview].y;
            if (y > 24 || velocity > 300) {
                [self leave:velocity];
            } else {
                [UIView animateWithDuration:0.35 delay:0 usingSpringWithDamping:1 initialSpringVelocity:0
                    options:UIViewAnimationOptionAllowUserInteraction animations:^{ self.transform = CGAffineTransformIdentity; }
                    completion:nil];
                [self schedule];
            }
            break;
        }
        default: break;
    }
}
- (void)schedule {
    [self.timer invalidate];
    // VoiceOver needs the time to read it and reach Undo.
    NSTimeInterval seconds = UIAccessibilityIsVoiceOverRunning() ? 10 : 5;
    __weak DatalithToast *weak = self;
    self.timer = [NSTimer scheduledTimerWithTimeInterval:seconds repeats:NO block:^(NSTimer *t) { [weak leave:0]; }];
}
- (void)leave:(CGFloat)velocity {
    [self.timer invalidate];
    if (shownToast == self) shownToast = nil;
    CGFloat height = self.bounds.size.height + 40;
    BOOL still = reduceMotion();
    [UIView animateWithDuration:still ? 0.12 : 0.3 delay:0 usingSpringWithDamping:1
        initialSpringVelocity:velocity / MAX(height, 1) options:UIViewAnimationOptionBeginFromCurrentState
        animations:^{
            self.alpha = 0;
            if (!still) self.transform = CGAffineTransformMakeTranslation(0, height);
        } completion:^(BOOL done) { [self removeFromSuperview]; }];
}
@end

void datalith_toast(const char *json) {
    NSDictionary *model = parse(json);
    dispatch_async(dispatch_get_main_queue(), ^{
        UIViewController *presenter = datalith_presenter();
        UINavigationController *navigation = presenter.navigationController;
        UIView *host = navigation.view ?: presenter.view;
        if (!model || !host) return;
        DatalithToast *previous = shownToast;
        DatalithToast *toast = [[DatalithToast alloc] initWithMessage:string(model[@"message"]) ?: @""
            action:string(model[@"action"]) identifier:[model[@"id"] unsignedLongLongValue]];
        [host addSubview:toast];
        // Above the toolbar. It floats over the bottom of the GPUI surface,
        // which UIKit tells through the surface's safe area; the toolbar
        // view itself is not in the window's hierarchy on iOS 26 and later.
        CGFloat lift = host.safeAreaInsets.bottom;
        if (presenter.view.window) {
            CGRect surface = [host convertRect:presenter.view.bounds fromView:presenter.view];
            CGFloat clear = CGRectGetMaxY(surface) - presenter.view.safeAreaInsets.bottom;
            lift = MAX(lift, host.bounds.size.height - clear);
        }
        NSLayoutYAxisAnchor *above = host.bottomAnchor;
        NSLayoutConstraint *wide = [toast.widthAnchor constraintEqualToConstant:520];
        wide.priority = UILayoutPriorityDefaultHigh;
        [NSLayoutConstraint activateConstraints:@[
            [toast.bottomAnchor constraintEqualToAnchor:above constant:-(lift + 10)],
            [toast.centerXAnchor constraintEqualToAnchor:host.centerXAnchor],
            [toast.leadingAnchor constraintGreaterThanOrEqualToAnchor:host.safeAreaLayoutGuide.leadingAnchor constant:16],
            [toast.trailingAnchor constraintLessThanOrEqualToAnchor:host.safeAreaLayoutGuide.trailingAnchor constant:-16],
            wide,
        ]];
        [host layoutIfNeeded];
        shownToast = toast;
        UIAccessibilityPostNotification(UIAccessibilityAnnouncementNotification, string(model[@"message"]));
        if (previous) {
            // One toast at a time: the new one cross-fades over the last.
            toast.alpha = 0;
            [previous.timer invalidate];
            [UIView animateWithDuration:0.18 animations:^{
                toast.alpha = 1;
                previous.alpha = 0;
            } completion:^(BOOL done) { [previous removeFromSuperview]; }];
        } else if (reduceMotion()) {
            toast.alpha = 0;
            [UIView animateWithDuration:0.18 animations:^{ toast.alpha = 1; }];
        } else {
            toast.alpha = 0;
            toast.transform = CGAffineTransformMakeTranslation(0, toast.bounds.size.height + 30);
            [UIView animateWithDuration:0.5 delay:0 usingSpringWithDamping:0.82 initialSpringVelocity:0
                options:UIViewAnimationOptionAllowUserInteraction animations:^{
                    toast.alpha = 1;
                    toast.transform = CGAffineTransformIdentity;
                } completion:nil];
        }
        [toast schedule];
    });
}
