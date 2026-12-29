#import <AppKit/AppKit.h>
#import <Carbon/Carbon.h>
#import <Foundation/Foundation.h>
#include <string.h>

static NSAppleEventDescriptor *make_obj_spec(OSType desired_class,
                                             NSAppleEventDescriptor *container,
                                             DescType key_form,
                                             NSAppleEventDescriptor *key_data) {
  NSAppleEventDescriptor *rec = [NSAppleEventDescriptor recordDescriptor];
  [rec setDescriptor:[NSAppleEventDescriptor descriptorWithTypeCode:desired_class]
          forKeyword:keyAEDesiredClass];
  [rec setDescriptor:(container ?: [NSAppleEventDescriptor nullDescriptor])
          forKeyword:keyAEContainer];
  [rec setDescriptor:[NSAppleEventDescriptor descriptorWithEnumCode:key_form]
          forKeyword:keyAEKeyForm];
  [rec setDescriptor:key_data forKeyword:keyAEKeyData];
  return [rec coerceToDescriptorType:typeObjectSpecifier];
}

static int url_matches_prefix(const char *tab_url, const char *prefix, size_t prefix_len) {
  if (!tab_url || prefix_len == 0) {
    return 0;
  }
  if (strncmp(tab_url, prefix, prefix_len) != 0) {
    return 0;
  }
  char next = tab_url[prefix_len];
  return next == '\0' || next == '/' || next == '?' || next == '#';
}

static void set_window_int_prop(NSAppleEventDescriptor *target,
                                SInt32 window_index,
                                OSType prop_code,
                                SInt32 value) {
  NSAppleEventDescriptor *win_spec =
      make_obj_spec('cwin', nil, formAbsolutePosition,
                    [NSAppleEventDescriptor descriptorWithInt32:window_index]);
  NSAppleEventDescriptor *prop_spec =
      make_obj_spec('prop', win_spec, formPropertyID,
                    [NSAppleEventDescriptor descriptorWithTypeCode:prop_code]);

  NSAppleEventDescriptor *evt =
      [NSAppleEventDescriptor appleEventWithEventClass:kAECoreSuite
                                               eventID:kAESetData
                                      targetDescriptor:target
                                              returnID:kAutoGenerateReturnID
                                         transactionID:kAnyTransactionID];
  [evt setParamDescriptor:prop_spec forKeyword:keyDirectObject];
  [evt setParamDescriptor:[NSAppleEventDescriptor descriptorWithInt32:value]
               forKeyword:keyAEData];
  [evt sendEventWithOptions:NSAppleEventSendNoReply timeout:1.0 error:NULL];
}

static void activate_target(NSAppleEventDescriptor *target) {
  NSAppleEventDescriptor *act =
      [NSAppleEventDescriptor appleEventWithEventClass:kAEMiscStandards
                                               eventID:kAEActivate
                                      targetDescriptor:target
                                              returnID:kAutoGenerateReturnID
                                         transactionID:kAnyTransactionID];
  [act sendEventWithOptions:NSAppleEventSendNoReply timeout:1.0 error:NULL];
}

int zbx_focus_chrome_tab(const char *prefix) {
  if (!prefix || prefix[0] == '\0') {
    return 0;
  }
  size_t prefix_len = strlen(prefix);

  @autoreleasepool {
    NSArray<NSRunningApplication *> *apps =
        [NSRunningApplication runningApplicationsWithBundleIdentifier:@"com.google.Chrome"];
    if (apps.count == 0) {
      return 0;
    }
    NSRunningApplication *chrome = apps[0];
    NSAppleEventDescriptor *target =
        [NSAppleEventDescriptor descriptorWithProcessIdentifier:chrome.processIdentifier];

    OSType k_all = kAEAll;
    NSAppleEventDescriptor *all_ord =
        [NSAppleEventDescriptor descriptorWithDescriptorType:typeAbsoluteOrdinal
                                                       bytes:&k_all
                                                      length:sizeof(k_all)];
    NSAppleEventDescriptor *all_windows = make_obj_spec('cwin', nil, formAbsolutePosition, all_ord);
    NSAppleEventDescriptor *all_tabs =
        make_obj_spec('CrTb', all_windows, formAbsolutePosition, all_ord);
    NSAppleEventDescriptor *all_urls =
        make_obj_spec('prop', all_tabs, formPropertyID,
                      [NSAppleEventDescriptor descriptorWithTypeCode:'URL ']);

    NSAppleEventDescriptor *evt =
        [NSAppleEventDescriptor appleEventWithEventClass:kAECoreSuite
                                                 eventID:kAEGetData
                                        targetDescriptor:target
                                                returnID:kAutoGenerateReturnID
                                           transactionID:kAnyTransactionID];
    [evt setParamDescriptor:all_urls forKeyword:keyDirectObject];

    NSError *err = nil;
    NSAppleEventDescriptor *reply = [evt sendEventWithOptions:NSAppleEventSendWaitForReply
                                                      timeout:2.0
                                                        error:&err];
    if (!reply || err) {
      return 0;
    }

    NSAppleEventDescriptor *win_list = [reply paramDescriptorForKeyword:keyDirectObject];
    NSInteger win_count = win_list.numberOfItems;
    for (NSInteger w = 1; w <= win_count; w++) {
      NSAppleEventDescriptor *tab_list = [win_list descriptorAtIndex:w];
      NSInteger tab_count = tab_list.numberOfItems;
      for (NSInteger t = 1; t <= tab_count; t++) {
        NSString *url_str = [tab_list descriptorAtIndex:t].stringValue;
        if (url_str && url_matches_prefix(url_str.UTF8String, prefix, prefix_len)) {
          set_window_int_prop(target, (SInt32)w, 'acTI', (SInt32)t);
          if (w != 1) {
            set_window_int_prop(target, (SInt32)w, 'pidx', 1);
          }
          activate_target(target);
          return 1;
        }
      }
    }
    return 0;
  }
}
