#import <EventKit/EventKit.h>
#import <Foundation/Foundation.h>
#include <stdlib.h>
#include <string.h>

static char *copy_utf8(NSString *str) {
  if (!str) return NULL;
  const char *utf8 = [str UTF8String];
  if (!utf8) return NULL;
  size_t len = strlen(utf8);
  char *buf = (char *)malloc(len + 1);
  if (!buf) return NULL;
  memcpy(buf, utf8, len + 1);
  return buf;
}

static char *json_error(NSString *code, NSString *message) {
  NSDictionary *payload = @{
    @"ok": @NO,
    @"errorCode": code ?: @"EVENTKIT_ERROR",
    @"error": message ?: @"Calendar fetch failed"
  };
  NSData *data = [NSJSONSerialization dataWithJSONObject:payload options:0 error:nil];
  NSString *str = [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding];
  return copy_utf8(str);
}

void kuro_fetch_free_string(char *ptr) {
  if (ptr) free(ptr);
}

char *kuro_fetch_eventkit_week(int64_t start_epoch_sec, int64_t end_epoch_sec) {
  @autoreleasepool {
    EKEventStore *store = [[EKEventStore alloc] init];
    dispatch_semaphore_t sem = dispatch_semaphore_create(0);
    __block BOOL granted = NO;
    __block NSError *authErr = nil;

    if (@available(macOS 14.0, *)) {
      [store requestFullAccessToEventsWithCompletion:^(BOOL ok, NSError * _Nullable err) {
        granted = ok;
        authErr = err;
        dispatch_semaphore_signal(sem);
      }];
    } else {
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
      [store requestAccessToEntityType:EKEntityTypeEvent completion:^(BOOL ok, NSError * _Nullable err) {
        granted = ok;
        authErr = err;
        dispatch_semaphore_signal(sem);
      }];
#pragma clang diagnostic pop
    }

    dispatch_time_t timeout = dispatch_time(DISPATCH_TIME_NOW, (int64_t)(15 * NSEC_PER_SEC));
    if (dispatch_semaphore_wait(sem, timeout) != 0) {
      return json_error(@"CALENDAR_TIMEOUT", @"Timed out waiting for macOS Calendar permission.");
    }
    if (!granted) {
      NSString *msg = authErr ? [authErr localizedDescription]
        : @"Calendar permission denied. Allow access in System Settings > Privacy & Security > Calendars, or use Import .ics.";
      return json_error(@"CALENDAR_ACCESS_DENIED", msg);
    }

    NSDate *start = [NSDate dateWithTimeIntervalSince1970:(NSTimeInterval)start_epoch_sec];
    NSDate *end = [NSDate dateWithTimeIntervalSince1970:(NSTimeInterval)end_epoch_sec];
    NSPredicate *pred = [store predicateForEventsWithStartDate:start endDate:end calendars:nil];
    NSArray<EKEvent *> *events = [store eventsMatchingPredicate:pred];

    NSDateFormatter *dateFmt = [[NSDateFormatter alloc] init];
    dateFmt.locale = [NSLocale localeWithLocaleIdentifier:@"en_US_POSIX"];
    dateFmt.timeZone = [NSTimeZone localTimeZone];
    dateFmt.dateFormat = @"yyyy-MM-dd";

    NSDateFormatter *timeFmt = [[NSDateFormatter alloc] init];
    timeFmt.locale = [NSLocale localeWithLocaleIdentifier:@"en_US_POSIX"];
    timeFmt.timeZone = [NSTimeZone localTimeZone];
    timeFmt.dateFormat = @"HH:mm";

    NSDateFormatter *occFmt = [[NSDateFormatter alloc] init];
    occFmt.locale = [NSLocale localeWithLocaleIdentifier:@"en_US_POSIX"];
    occFmt.timeZone = [NSTimeZone localTimeZone];
    occFmt.dateFormat = @"yyyy-MM-dd'T'HH:mm";

    NSMutableArray *out = [NSMutableArray arrayWithCapacity:events.count];
    for (EKEvent *ev in events) {
      if (!ev.startDate) continue;
      NSString *evId = ev.calendarItemExternalIdentifier ?: ev.eventIdentifier ?: @"";
      NSString *occStart = [occFmt stringFromDate:(ev.occurrenceDate ?: ev.startDate)];
      NSString *localDate = [dateFmt stringFromDate:ev.startDate];
      NSString *timeLabel = ev.allDay ? @"" : [timeFmt stringFromDate:ev.startDate];
      NSInteger mins = 0;
      if (!ev.allDay && ev.endDate && [ev.endDate compare:ev.startDate] == NSOrderedDescending) {
        mins = (NSInteger)llround([ev.endDate timeIntervalSinceDate:ev.startDate] / 60.0);
      }
      BOOL declined = NO;
      for (EKParticipant *p in ev.attendees) {
        if (p.isCurrentUser && p.participantStatus == EKParticipantStatusDeclined) {
          declined = YES;
          break;
        }
      }
      BOOL busy = (ev.availability != EKEventAvailabilityFree);
      BOOL cancelled = (ev.status == EKEventStatusCanceled);

      [out addObject:@{
        @"sourcePrefix": @"ek",
        @"eventId": evId,
        @"occurrenceStart": occStart ?: localDate,
        @"localDate": localDate ?: @"",
        @"startTimeLabel": ev.allDay ? [NSNull null] : (timeLabel ?: @""),
        @"title": ev.title ?: @"",
        @"minutes": mins > 0 ? @(mins) : [NSNull null],
        @"allDay": @(ev.allDay),
        @"busy": @(busy),
        @"cancelled": @(cancelled),
        @"declined": @(declined)
      }];
    }

    NSDictionary *payload = @{ @"ok": @YES, @"events": out };
    NSData *data = [NSJSONSerialization dataWithJSONObject:payload options:0 error:nil];
    NSString *str = [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding];
    return copy_utf8(str);
  }
}
