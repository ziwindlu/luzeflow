#import <Foundation/Foundation.h>

NS_ASSUME_NONNULL_BEGIN

@interface LFProxySettings : NSObject
- (instancetype)initWithJournalURL:(NSURL *)url;
- (BOOL)enablePort:(uint16_t)port error:(NSError **)error;
- (BOOL)restore:(NSError **)error;
- (BOOL)isApplied:(NSError **)error;
- (BOOL)hasJournal;
- (instancetype)init NS_UNAVAILABLE;
@end

#ifdef LF_PROXY_SETTINGS_INTERNAL
@protocol LFProxyPreferences <NSObject>
- (BOOL)lock:(NSError **)error;
- (void)unlock;
- (nullable NSDictionary *)networkState:(NSError **)error;
- (nullable NSDictionary *)configurationFor:(NSDictionary *)network
                             requireEnabled:(BOOL)requireEnabled error:(NSError **)error;
- (BOOL)commit:(NSDictionary *)configuration forNetwork:(NSDictionary *)network error:(NSError **)error;
- (BOOL)apply:(NSError **)error;
@end

@interface LFProxySettings (Preferences)
- (id<LFProxyPreferences>)preferences;
- (uid_t)journalOwner;
- (void)waitForPropagation;
@end
#endif

NS_ASSUME_NONNULL_END
