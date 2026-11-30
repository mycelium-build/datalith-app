#import <XCTest/XCTest.h>

/// Press a physical keyboard usage through the XCTest device session.
@interface XCUIDevice (KeyboardTestInput)
- (BOOL)pressKeyboardUsage:(unsigned int)usage error:(NSError **)error;
@end
