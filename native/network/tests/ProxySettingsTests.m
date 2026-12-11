#define LF_PROXY_SETTINGS_INTERNAL
#import "../ProxySettings.h"
#include <stdio.h>
#include <stdlib.h>
#include <sys/stat.h>
#include <unistd.h>

#define CHECK(...) do { if (!(__VA_ARGS__)) { \
    fprintf(stderr, "%s:%d: %s\n", __FILE__, __LINE__, #__VA_ARGS__); abort(); \
} } while (0)

static BOOL Denied(NSError **error) {
    if (error) *error = [NSError errorWithDomain:@"FakePreferences" code:1
                                        userInfo:@{NSLocalizedDescriptionKey: @"Injected failure"}];
    return NO;
}

static NSDictionary *Replacing(NSDictionary *values, NSString *key, id value) {
    NSMutableDictionary *result = [values mutableCopy];
    result[key] = value;
    return result;
}

static NSDictionary *Target(uint16_t port) {
    return @{@"HTTPEnable": @1, @"HTTPProxy": @"127.0.0.1", @"HTTPPort": @(port),
             @"HTTPSEnable": @1, @"HTTPSProxy": @"127.0.0.1", @"HTTPSPort": @(port)};
}

@interface FakePreferences : NSObject <LFProxyPreferences>
@property NSURL *journal;
@property NSDictionary *disk;
@property NSDictionary *live;
@property NSDictionary *scoped;
@property NSString *location;
@property NSArray *primaries;
@property BOOL locked;
@property BOOL denyLock;
@property BOOL missingService;
@property BOOL disabled;
@property BOOL restricted;
@property NSUInteger commits;
@property NSUInteger applies;
@property NSUInteger failedCommits;
@property NSUInteger failedApplies;
@property NSUInteger ignoredApplies;
@property NSString *crashPoint;
@property (copy) void (^afterApply)(void);
@end

@implementation FakePreferences
- (instancetype)init {
    if ((self = [super init])) {
        _disk = @{};
        _live = @{};
        _location = @"Home";
        _primaries = @[@"WiFi"];
    }
    return self;
}

- (BOOL)lock:(NSError **)error {
    CHECK(!self.locked);
    if (self.denyLock) return Denied(error);
    self.locked = YES;
    return YES;
}

- (void)unlock {
    CHECK(self.locked);
    self.locked = NO;
}

- (NSDictionary *)networkState:(NSError **)error {
    (void)error;
    CHECK(self.locked);
    return @{@"set": self.location, @"primaries": self.primaries, @"restricted": @(self.restricted),
             @"effective": self.scoped ? @[self.live, self.scoped] : @[self.live]};
}

- (NSDictionary *)configurationFor:(NSDictionary *)network requireEnabled:(BOOL)enabled error:(NSError **)error {
    CHECK(self.locked);
    if (self.missingService || (enabled && self.disabled) ||
        ![network[@"set"] isEqual:@"Home"] || ![network[@"service"] isEqual:@"WiFi"]) {
        Denied(error);
        return nil;
    }
    return self.disk;
}

- (void)crashAt:(NSString *)point {
    if ([point isEqual:self.crashPoint]) {
        self.crashPoint = nil;
        @throw [NSException exceptionWithName:@"SimulatedProcessDeath" reason:point userInfo:nil];
    }
}

- (BOOL)commit:(NSDictionary *)configuration forNetwork:(NSDictionary *)network error:(NSError **)error {
    CHECK(self.locked && !self.restricted);
    CHECK([network[@"set"] isEqual:@"Home"] && [network[@"service"] isEqual:@"WiFi"]);
    NSDictionary *journal = [NSDictionary dictionaryWithContentsOfURL:self.journal error:error];
    CHECK([journal[@"set"] isEqual:network[@"set"]] && [journal[@"service"] isEqual:network[@"service"]]);
    CHECK([journal[@"phase"] isEqual:@"prepared"] || [journal[@"phase"] isEqual:@"restoring"]);
    struct stat info;
    CHECK(!lstat(self.journal.fileSystemRepresentation, &info));
    CHECK(S_ISREG(info.st_mode) && (info.st_mode & 07777) == 0600 && info.st_uid == geteuid());
    self.commits++;
    [self crashAt:@"beforeCommit"];
    if (self.failedCommits) {
        self.failedCommits--;
        return Denied(error);
    }
    self.disk = [configuration copy];
    [self crashAt:@"afterCommit"];
    return YES;
}

- (BOOL)apply:(NSError **)error {
    CHECK(self.locked && !self.restricted);
    self.applies++;
    if (self.failedApplies) {
        self.failedApplies--;
        return Denied(error);
    }
    if (self.ignoredApplies) {
        self.ignoredApplies--;
    } else if ([self.primaries isEqual:@[@"WiFi"]]) {
        self.live = self.disk;
        if (self.scoped) self.scoped = self.disk;
    }
    if (self.afterApply) self.afterApply();
    [self crashAt:@"afterApply"];
    return YES;
}
@end

@interface TestSettings : LFProxySettings
@property FakePreferences *fake;
@end

@implementation TestSettings
- (id<LFProxyPreferences>)preferences { return self.fake; }
- (uid_t)journalOwner { return geteuid(); }
- (void)waitForPropagation {}
@end

static TestSettings *WithPreferences(FakePreferences *prefs) {
    TestSettings *settings = [[TestSettings alloc] initWithJournalURL:prefs.journal];
    settings.fake = prefs;
    return settings;
}

static void Run(const char *name, void (^test)(TestSettings *, FakePreferences *)) {
    @autoreleasepool {
        NSURL *temporary = [NSURL fileURLWithPath:NSTemporaryDirectory() isDirectory:YES];
        NSURL *directory = [temporary URLByAppendingPathComponent:NSUUID.UUID.UUIDString isDirectory:YES];
        NSError *error = nil;
        CHECK([NSFileManager.defaultManager createDirectoryAtURL:directory withIntermediateDirectories:NO
                                                       attributes:@{NSFilePosixPermissions: @0700} error:&error]);
        FakePreferences *prefs = [FakePreferences new];
        prefs.journal = [directory URLByAppendingPathComponent:@"proxy.plist"];
        test(WithPreferences(prefs), prefs);
        CHECK(!prefs.locked);
        CHECK([NSFileManager.defaultManager removeItemAtURL:directory error:&error]);
        printf("PASS %s\n", name);
    }
}

static void Crash(NSString *point, FakePreferences *prefs, void (^operation)(void)) {
    prefs.crashPoint = point;
    @try {
        operation();
        CHECK(NO);
    } @catch (NSException *exception) {
        CHECK([exception.name isEqual:@"SimulatedProcessDeath"] && [exception.reason isEqual:point]);
    }
    CHECK(!prefs.locked);
}

int main(void) {
    @autoreleasepool {
        Run("manual backup, missing keys, retarget and idempotence", ^(TestSettings *settings, FakePreferences *prefs) {
            NSDictionary *original = @{@"HTTPEnable": @1, @"HTTPProxy": @"old.example",
                                       @"HTTPSProxy": @"disabled.example", @"HTTPSPort": @2345,
                                       @"SOCKSEnable": @1, @"SOCKSProxy": @"socks.example", @"SOCKSPort": @1080,
                                       @"ExceptionsList": @[@"*.local"], @"ExcludeSimpleHostnames": @1};
            prefs.disk = original;
            prefs.live = @{@"HTTPEnable": @1, @"HTTPProxy": @"old.example", @"HTTPPort": @80, @"HTTPSEnable": @0};
            NSError *error = nil;
            CHECK(![settings isApplied:&error] && !error && !settings.hasJournal);
            CHECK([settings enablePort:7890 error:&error]);
            CHECK(prefs.commits == 1 && prefs.applies == 1 && [settings isApplied:&error]);
            CHECK([prefs.disk[@"SOCKSProxy"] isEqual:original[@"SOCKSProxy"]]);
            CHECK([prefs.disk[@"ExceptionsList"] isEqual:original[@"ExceptionsList"]]);
            CHECK([settings enablePort:7890 error:&error] && prefs.commits == 1);
            prefs.disk = Replacing(prefs.disk, @"ExceptionsList", @[@"updated.example"]);
            CHECK([settings enablePort:9782 error:&error] && [settings isApplied:&error]);
            CHECK([prefs.live[@"HTTPSPort"] isEqual:@9782]);
            CHECK([WithPreferences(prefs) restore:&error] && !settings.hasJournal);
            CHECK([prefs.disk isEqual:Replacing(original, @"ExceptionsList", @[@"updated.example"])]);
            CHECK(prefs.commits == 3 && prefs.applies == 3 && [prefs.disk isEqual:prefs.live]);
            CHECK([settings restore:&error] && prefs.commits == 3 && prefs.applies == 3);
        });

        Run("ambiguous service, approval, policy and PAC conflicts", ^(TestSettings *settings, FakePreferences *prefs) {
            NSError *error = nil;
            CHECK(![settings enablePort:0 error:&error] && error);
            for (NSArray *primaries in @[@[], @[@"WiFi", @"Ethernet"]]) {
                prefs.primaries = primaries;
                CHECK(![settings enablePort:7890 error:&error] && error);
            }
            prefs.primaries = @[@"WiFi"];
            prefs.denyLock = YES;
            CHECK(![settings enablePort:7890 error:&error] && error);
            prefs.denyLock = NO;
            prefs.restricted = YES;
            CHECK(![settings enablePort:7890 error:&error] && error);
            prefs.restricted = NO;
            prefs.disabled = YES;
            CHECK(![settings enablePort:7890 error:&error] && error);
            prefs.disabled = NO;
            prefs.disk = @{@"ProxyAutoConfigEnable": @1};
            CHECK(![settings enablePort:7890 error:&error] && error);
            prefs.disk = @{};
            prefs.live = @{@"ProxyAutoDiscoveryEnable": @1};
            CHECK(![settings enablePort:7890 error:&error] && error);
            prefs.live = @{};
            prefs.scoped = @{@"ProxyAutoConfigEnable": @1};
            CHECK(![settings enablePort:7890 error:&error] && error);
            prefs.scoped = Target(3128);
            CHECK(![settings enablePort:7890 error:&error] && error);
            CHECK(!settings.hasJournal && !prefs.commits && !prefs.applies);
        });

        Run("whole-group ownership and foreign changes", ^(TestSettings *settings, FakePreferences *prefs) {
            NSError *error = nil;
            CHECK([settings enablePort:7890 error:&error]);
            prefs.disk = Replacing(prefs.disk, @"HTTPEnable", @0);
            prefs.disk = Replacing(prefs.disk, @"SOCKSPort", @9000);
            prefs.live = prefs.disk;
            CHECK(![settings isApplied:&error] && error && settings.hasJournal);
            CHECK(![settings enablePort:9782 error:&error] && prefs.commits == 1);
            CHECK(![settings restore:&error] && [error.localizedDescription containsString:@"HTTP"]);
            CHECK(!settings.hasJournal && prefs.commits == 2 && prefs.applies == 2);
            CHECK([prefs.disk isEqual:@{@"HTTPEnable": @0, @"HTTPProxy": @"127.0.0.1",
                                        @"HTTPPort": @7890, @"SOCKSPort": @9000}]);
            CHECK([prefs.disk isEqual:prefs.live] && [settings restore:&error]);
        });

        Run("effective-only drift, restrictions and lost service", ^(TestSettings *settings, FakePreferences *prefs) {
            NSError *error = nil;
            CHECK([settings enablePort:7890 error:&error]);
            prefs.scoped = Target(12345);
            CHECK(![settings isApplied:&error] && error);
            CHECK(![settings restore:&error] && error && settings.hasJournal && prefs.commits == 1);
            CHECK([prefs.scoped isEqual:Target(12345)] && prefs.applies == 1);
            prefs.scoped = nil;
            prefs.restricted = YES;
            CHECK(![settings restore:&error] && settings.hasJournal && prefs.commits == 1);
            prefs.restricted = NO;
            prefs.missingService = YES;
            CHECK(![settings restore:&error] && settings.hasJournal && prefs.commits == 1);
            prefs.missingService = NO;
            CHECK([settings restore:&error] && !settings.hasJournal && !prefs.disk.count);
        });

        for (NSString *newLocation in @[@"Home", @"Office"]) {
            Run([@"restore recorded service after switch to " stringByAppendingString:newLocation].UTF8String,
                ^(TestSettings *settings, FakePreferences *prefs) {
                NSError *error = nil;
                CHECK([settings enablePort:7890 error:&error]);
                prefs.location = newLocation;
                prefs.primaries = @[@"Ethernet"];
                prefs.live = Target(3128);
                CHECK(![settings isApplied:&error] && error);
                CHECK([settings restore:&error] && !settings.hasJournal);
                CHECK(!prefs.disk.count && [prefs.live isEqual:Target(3128)]);
            });
        }

        Run("commit, apply and effective readback rollbacks", ^(TestSettings *settings, FakePreferences *prefs) {
            NSError *error = nil;
            prefs.failedCommits = 1;
            CHECK(![settings enablePort:7890 error:&error] && error && !settings.hasJournal);
            CHECK(prefs.commits == 1 && !prefs.applies && !prefs.disk.count);
            prefs.failedApplies = 1;
            CHECK(![settings enablePort:7890 error:&error] && error && !settings.hasJournal);
            CHECK(prefs.commits == 3 && prefs.applies == 2 && !prefs.disk.count && !prefs.live.count);
            prefs.ignoredApplies = 1;
            CHECK(![settings enablePort:7890 error:&error] && error && !settings.hasJournal);
            CHECK(prefs.commits == 5 && prefs.applies == 4 && !prefs.disk.count && !prefs.live.count);
        });

        for (NSString *point in @[@"beforeCommit", @"afterCommit", @"afterApply"]) {
            Run([@"restart during initial enable " stringByAppendingString:point].UTF8String,
                ^(TestSettings *settings, FakePreferences *prefs) {
                NSError *error = nil;
                prefs.disk = prefs.live = @{@"HTTPProxy": @"remember-me"};
                Crash(point, prefs, ^{ [settings enablePort:7890 error:NULL]; });
                TestSettings *restarted = WithPreferences(prefs);
                CHECK(restarted.hasJournal && ![restarted isApplied:&error] && error);
                CHECK(![restarted enablePort:9782 error:&error] && prefs.commits == 1);
                CHECK([restarted restore:&error] && !restarted.hasJournal);
                CHECK([prefs.live isEqual:@{@"HTTPProxy": @"remember-me"}] && [prefs.disk isEqual:prefs.live]);
            });
            Run([@"restart during retarget " stringByAppendingString:point].UTF8String,
                ^(TestSettings *settings, FakePreferences *prefs) {
                NSError *error = nil;
                prefs.disk = prefs.live = Target(1234);
                CHECK([settings enablePort:7890 error:&error]);
                Crash(point, prefs, ^{ [settings enablePort:9782 error:NULL]; });
                CHECK([WithPreferences(prefs) restore:&error] && !settings.hasJournal);
                CHECK([prefs.disk isEqual:Target(1234)] && [prefs.live isEqual:prefs.disk]);
            });
            Run([@"restart during restore " stringByAppendingString:point].UTF8String,
                ^(TestSettings *settings, FakePreferences *prefs) {
                NSError *error = nil;
                CHECK([settings enablePort:7890 error:&error]);
                Crash(point, prefs, ^{ [settings restore:NULL]; });
                NSUInteger before = prefs.commits;
                CHECK([WithPreferences(prefs) restore:&error] && !settings.hasJournal);
                CHECK(prefs.commits == before + [point isEqual:@"beforeCommit"]);
                CHECK(!prefs.disk.count && !prefs.live.count);
            });
        }

        Run("failed recovery retains progress across retries", ^(TestSettings *settings, FakePreferences *prefs) {
            NSError *error = nil;
            CHECK([settings enablePort:7890 error:&error]);
            prefs.disk = prefs.live = Replacing(prefs.disk, @"HTTPSPort", @3131);
            prefs.failedCommits = 1;
            CHECK(![settings restore:&error] && settings.hasJournal && prefs.commits == 2);
            prefs.disk = prefs.live = Target(7890);
            prefs.failedApplies = 1;
            CHECK(![WithPreferences(prefs) restore:&error] && settings.hasJournal && prefs.commits == 3);
            CHECK([prefs.disk isEqual:@{@"HTTPSEnable": @1, @"HTTPSProxy": @"127.0.0.1", @"HTTPSPort": @7890}]);
            CHECK(![WithPreferences(prefs) restore:&error] && !settings.hasJournal && prefs.commits == 3);
            CHECK([prefs.disk isEqual:prefs.live] && [error.localizedDescription containsString:@"HTTPS"]);
        });

        Run("failed rollback verifies effective values on retry", ^(TestSettings *settings, FakePreferences *prefs) {
            NSError *error = nil;
            __weak FakePreferences *weakPrefs = prefs;
            prefs.afterApply = ^{
                weakPrefs.afterApply = nil;
                weakPrefs.missingService = YES;
            };
            CHECK(![settings enablePort:7890 error:&error] && error && settings.hasJournal);
            CHECK([prefs.disk isEqual:Target(7890)] && [prefs.live isEqual:prefs.disk]);
            prefs.missingService = NO;
            prefs.failedApplies = 1;
            CHECK(![WithPreferences(prefs) restore:&error] && settings.hasJournal);
            CHECK(!prefs.disk.count && [prefs.live isEqual:Target(7890)]);
            NSUInteger commits = prefs.commits;
            prefs.ignoredApplies = 1;
            CHECK(![WithPreferences(prefs) restore:&error] && settings.hasJournal);
            CHECK([WithPreferences(prefs) restore:&error] && !settings.hasJournal);
            CHECK(prefs.commits == commits && !prefs.disk.count && !prefs.live.count);
        });

        Run("journal write failure precedes system writes", ^(TestSettings *settings, FakePreferences *prefs) {
            NSURL *directory = prefs.journal.URLByDeletingLastPathComponent;
            CHECK(!chmod(directory.fileSystemRepresentation, 0777));
            NSError *error = nil;
            CHECK(![settings enablePort:7890 error:&error] && error && !settings.hasJournal);
            CHECK(!prefs.commits && !prefs.applies);
            CHECK(!chmod(directory.fileSystemRepresentation, 0700));
        });

        Run("corruption, mode and symlink fail closed", ^(TestSettings *settings, FakePreferences *prefs) {
            NSError *error = nil;
            CHECK([settings enablePort:7890 error:&error]);
            NSData *valid = [NSData dataWithContentsOfURL:prefs.journal];
            CHECK(!chmod(prefs.journal.fileSystemRepresentation, 0644));
            CHECK(settings.hasJournal && ![settings restore:&error] && error);
            CHECK(!chmod(prefs.journal.fileSystemRepresentation, 0600));
            for (NSData *invalid in @[[@"broken" dataUsingEncoding:NSUTF8StringEncoding],
                                      [NSPropertyListSerialization dataWithPropertyList:@{@"version": @1}
                                          format:NSPropertyListBinaryFormat_v1_0 options:0 error:&error]]) {
                CHECK([invalid writeToURL:prefs.journal options:0 error:&error]);
                CHECK(settings.hasJournal && ![settings isApplied:&error] && error);
                CHECK(![settings enablePort:9782 error:&error] && ![settings restore:&error] && settings.hasJournal);
            }
            CHECK(!unlink(prefs.journal.fileSystemRepresentation));
            CHECK(!symlink("missing-journal", prefs.journal.fileSystemRepresentation));
            CHECK(settings.hasJournal && ![settings restore:&error] && error);
            CHECK(prefs.commits == 1 && prefs.applies == 1 && [prefs.disk isEqual:Target(7890)]);
            CHECK(!unlink(prefs.journal.fileSystemRepresentation));
            CHECK([valid writeToURL:prefs.journal options:0 error:&error]);
            CHECK(!chmod(prefs.journal.fileSystemRepresentation, 0600));
            CHECK([settings restore:&error] && !settings.hasJournal);
        });
    }
    return 0;
}
