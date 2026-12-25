#import <XCTest/XCTest.h>

#if TARGET_OS_SIMULATOR
// XCTest's simulator event API lets the test send one uninterrupted sequence
// of touches. XCUIElement.tap() waits for the app to settle after each key.
@interface XCPointerEventPath : NSObject
- (instancetype)initForTouchAtPoint:(CGPoint)point offset:(NSTimeInterval)offset;
- (void)liftUpAtOffset:(NSTimeInterval)offset;
@end

@interface XCUIElement (KeyboardEvents)
@property(nonatomic, readonly) NSInteger displayID;
@property(nonatomic, readonly) NSInteger interfaceOrientation;
@end

@interface XCSynthesizedEventRecord : NSObject
- (instancetype)initWithName:(NSString *)name displayID:(NSUInteger)displayID interfaceOrientation:(NSInteger)orientation;
- (void)addPointerEventPath:(XCPointerEventPath *)path;
@end

@interface XCUIDevice (KeyboardEvents)
- (id)eventSynthesizer;
@end
@interface NSObject (KeyboardEvents)
- (void)synthesizeEvent:(XCSynthesizedEventRecord *)event completion:(void (^)(BOOL, NSError *))completion;
@end
#endif
