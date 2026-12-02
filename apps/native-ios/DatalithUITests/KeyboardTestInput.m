#import "KeyboardTestInput.h"

// XCTest's text synthesis can consume control characters before they reach UIKit.
// This interface belongs exclusively to the UI-test runner.
@protocol KeyboardEventFactory <NSObject>
+ (id)deviceEventWithPage:(unsigned int)page usage:(unsigned int)usage duration:(double)seconds;
@end

@interface XCUIDevice (DeviceEvents)
- (BOOL)performDeviceEvent:(id)event error:(NSError **)error;
@end

@implementation XCUIDevice (KeyboardTestInput)
- (BOOL)pressKeyboardUsage:(unsigned int)usage error:(NSError **)error {
  Class<KeyboardEventFactory> factory = NSClassFromString(@"XCDeviceEvent");
  if (![factory respondsToSelector:@selector(deviceEventWithPage:usage:duration:)] ||
      ![self respondsToSelector:@selector(performDeviceEvent:error:)]) {
    if (error) *error = [NSError errorWithDomain:@"KeyboardTestInput" code:1 userInfo:@{
      NSLocalizedDescriptionKey: @"The installed XCTest runner cannot send a keyboard HID usage."
    }];
    return NO;
  }
  id event = [factory deviceEventWithPage:0x07 usage:usage duration:0.05];
  return [self performDeviceEvent:event error:error];
}
@end
