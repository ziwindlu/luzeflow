#define LF_PROXY_SETTINGS_INTERNAL
#import "ProxySettings.h"
#import <SystemConfiguration/SystemConfiguration.h>
#include <errno.h>
#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>

static BOOL LFFail(NSError **error, NSString *message) {
    if (error) {
        *error = [NSError errorWithDomain:@"Luzeflow.ProxySettings" code:1
                                 userInfo:@{NSLocalizedDescriptionKey: message}];
    }
    return NO;
}

static BOOL LFSCError(NSError **error, NSString *operation) {
    int status = SCError();
    return LFFail(error, [NSString stringWithFormat:@"%@失败（%d，%s）", operation, status, SCErrorString(status)]);
}

static BOOL LFFileError(NSError **error, NSString *operation, int code) {
    NSError *cause = [NSError errorWithDomain:NSPOSIXErrorDomain code:code userInfo:nil];
    return LFFail(error, [NSString stringWithFormat:@"%@失败（%@）", operation, cause.localizedDescription]);
}

static BOOL LFIdentifier(id value) {
    return [value isKindOfClass:NSString.class] && [value length] > 0 &&
        ![value containsString:@"/"] && ![value isEqual:@"."] && ![value isEqual:@".."];
}

static NSArray<NSString *> *LFProtocols(void) {
    return @[@"HTTP", @"HTTPS"];
}

static NSArray<NSString *> *LFKeys(NSString *group) {
    return [group isEqual:@"HTTP"] ? @[@"HTTPEnable", @"HTTPProxy", @"HTTPPort"]
                                   : @[@"HTTPSEnable", @"HTTPSProxy", @"HTTPSPort"];
}

static NSDictionary *LFGroup(NSDictionary *configuration, NSString *group) {
    NSMutableDictionary *values = [NSMutableDictionary dictionary];
    for (NSString *key in LFKeys(group)) values[key] = configuration[key];
    return values;
}

static void LFReplaceGroup(NSMutableDictionary *configuration, NSString *group, NSDictionary *values) {
    for (NSString *key in LFKeys(group)) configuration[key] = values[key];
}

static NSDictionary *LFTarget(NSString *group, NSNumber *port) {
    NSArray *keys = LFKeys(group);
    return @{keys[0]: @1, keys[1]: @"127.0.0.1", keys[2]: port};
}

static BOOL LFInteger(id value, NSInteger minimum, NSInteger maximum) {
    if (![value isKindOfClass:NSNumber.class]) return NO;
    NSInteger number = [value integerValue];
    return number >= minimum && number <= maximum && [value isEqual:@(number)];
}

static BOOL LFValidGroup(NSDictionary *values, NSString *group) {
    if (![values isKindOfClass:NSDictionary.class] || ![values isEqual:LFGroup(values, group)]) return NO;
    NSArray *keys = LFKeys(group);
    NSNumber *enabled = values[keys[0]];
    NSString *host = values[keys[1]];
    NSNumber *port = values[keys[2]];
    return (!enabled || LFInteger(enabled, 0, 1)) && (!host || [host isKindOfClass:NSString.class]) &&
        (!port || LFInteger(port, 0, UINT16_MAX)) &&
        (!enabled.boolValue || (host.length && (!port || port.integerValue > 0)));
}

static BOOL LFEffectiveMatches(NSDictionary *effective, NSString *group, NSDictionary *expected) {
    NSDictionary *actual = LFGroup(effective, group);
    if (!LFValidGroup(actual, group) || !LFValidGroup(expected, group)) return NO;
    NSArray *keys = LFKeys(group);
    BOOL enabled = [expected[keys[0]] boolValue];
    if (enabled != [actual[keys[0]] boolValue]) return NO;
    if (!enabled) return YES;
    NSNumber *defaultPort = [group isEqual:@"HTTP"] ? @80 : @443;
    return [expected[keys[1]] isEqual:actual[keys[1]]] &&
        [(expected[keys[2]] ?: defaultPort) isEqual:(actual[keys[2]] ?: defaultPort)];
}

static BOOL LFAutomatic(NSDictionary *configuration) {
    for (NSString *key in @[@"ProxyAutoConfigEnable", @"ProxyAutoDiscoveryEnable"]) {
        id flag = configuration[key];
        if (flag && ![flag isEqual:@0]) return YES;
    }
    return NO;
}

static BOOL LFProxyPolicy(NSDictionary *configuration) {
    return LFAutomatic(configuration) || LFGroup(configuration, @"HTTP").count ||
        LFGroup(configuration, @"HTTPS").count;
}

static BOOL LFForcedProxies(void) {
    if (CFPreferencesAppValueIsForced(CFSTR("Proxies"), CFSTR("com.apple.SystemConfiguration"))) return YES;
    for (NSString *key in @[@"ProxyType", @"ProxyServer", @"ProxyPACURL"]) {
        if (CFPreferencesAppValueIsForced((__bridge CFStringRef)key, CFSTR("com.apple.proxy.http.global"))) return YES;
    }
    return NO;
}

@interface LFSystemProxyPreferences : NSObject <LFProxyPreferences>
@end

@implementation LFSystemProxyPreferences {
    SCPreferencesRef _prefs;
    SCDynamicStoreRef _store;
}

- (BOOL)lock:(NSError **)error {
    _prefs = SCPreferencesCreateWithAuthorization(NULL, CFSTR("Luzeflow System Proxy"), NULL, NULL);
    if (!_prefs || !SCPreferencesLock(_prefs, false)) return LFSCError(error, @"锁定网络偏好设置");
    _store = SCDynamicStoreCreate(NULL, CFSTR("Luzeflow System Proxy"), NULL, NULL);
    if (!_store) {
        LFSCError(error, @"打开网络动态存储");
        [self unlock];
        return NO;
    }
    return YES;
}

- (void)unlock {
    SCPreferencesUnlock(_prefs);
}

- (void)dealloc {
    if (_store) CFRelease(_store);
    if (_prefs) CFRelease(_prefs);
}

- (NSDictionary *)networkState:(NSError **)error {
    SCPreferencesSynchronize(_prefs);
    SCNetworkSetRef current = SCNetworkSetCopyCurrent(_prefs);
    if (!current) {
        LFSCError(error, @"读取当前网络位置");
        return nil;
    }
    NSString *setID = [(__bridge NSString *)SCNetworkSetGetSetID(current) copy];
    CFRelease(current);
    NSArray *keys = @[@"Setup:", @"State:/Network/Global/IPv4", @"State:/Network/Global/IPv6",
                      @"State:/Network/Global/Proxies", @"Setup:/Network/Global/Proxies"];
    NSDictionary *state = CFBridgingRelease(SCDynamicStoreCopyMultiple(_store, (__bridge CFArrayRef)keys, NULL));
    NSDictionary *effective = CFBridgingRelease(SCDynamicStoreCopyProxies(_store));
    NSDictionary *again = CFBridgingRelease(SCDynamicStoreCopyMultiple(_store, (__bridge CFArrayRef)keys, NULL));
    if (!state || !effective || !again) {
        LFSCError(error, @"读取生效网络设置");
        return nil;
    }
    for (NSString *key in keys) {
        if (state[key] && ![state[key] isKindOfClass:NSDictionary.class]) {
            LFFail(error, @"生效网络设置格式无效");
            return nil;
        }
    }
    if (!LFIdentifier(setID) || ![state isEqual:again] ||
        ![state[@"Setup:"][@"CurrentSet"] isEqual:[@"/Sets/" stringByAppendingString:setID]]) {
        LFFail(error, @"网络位置或生效设置正在切换");
        return nil;
    }
    NSMutableSet *primaries = [NSMutableSet set];
    NSMutableArray *views = [NSMutableArray arrayWithObject:effective];
    NSDictionary *scoped = effective[@"__SCOPED__"];
    if (scoped && ![scoped isKindOfClass:NSDictionary.class]) {
        LFFail(error, @"无法确认接口的生效代理");
        return nil;
    }
    for (NSString *key in @[@"State:/Network/Global/IPv4", @"State:/Network/Global/IPv6"]) {
        NSDictionary *family = state[key];
        NSString *primary = family[@"PrimaryService"];
        if (primary) {
            if (!LFIdentifier(primary)) {
                LFFail(error, @"无法识别主用网络服务");
                return nil;
            }
            [primaries addObject:primary];
            NSString *interface = family[@"PrimaryInterface"];
            NSDictionary *view = interface ? scoped[interface] : nil;
            if (view) {
                if (![view isKindOfClass:NSDictionary.class]) {
                    LFFail(error, @"接口代理设置格式无效");
                    return nil;
                }
                [views addObject:view];
            }
        }
    }
    BOOL restricted = LFForcedProxies() || LFProxyPolicy(state[@"Setup:/Network/Global/Proxies"]);
    NSArray *supplemental = effective[@"__SUPPLEMENTAL__"];
    if (supplemental && ![supplemental isKindOfClass:NSArray.class]) {
        LFFail(error, @"无法识别附加代理设置");
        return nil;
    }
    for (NSDictionary *entry in supplemental) {
        if (![entry isKindOfClass:NSDictionary.class] || LFProxyPolicy(entry)) restricted = YES;
    }
    return @{@"set": setID, @"primaries": primaries.allObjects, @"effective": views, @"restricted": @(restricted)};
}

- (SCNetworkProtocolRef)copyProtocolFor:(NSDictionary *)network requireEnabled:(BOOL)enabled
                                  error:(NSError **)error CF_RETURNS_RETAINED {
    SCNetworkSetRef location = SCNetworkSetCopy(_prefs, (__bridge CFStringRef)network[@"set"]);
    if (!location) {
        LFSCError(error, @"定位记录中的网络位置");
        return NULL;
    }
    NSArray *services = CFBridgingRelease(SCNetworkSetCopyServices(location));
    CFRelease(location);
    for (id item in services) {
        SCNetworkServiceRef service = (__bridge SCNetworkServiceRef)item;
        if (![network[@"service"] isEqual:(__bridge NSString *)SCNetworkServiceGetServiceID(service)]) continue;
        SCNetworkProtocolRef protocol = SCNetworkServiceCopyProtocol(service, kSCNetworkProtocolTypeProxies);
        if (!protocol) {
            LFSCError(error, @"读取服务代理协议");
        } else if (enabled && (!SCNetworkServiceGetEnabled(service) || !SCNetworkProtocolGetEnabled(protocol))) {
            CFRelease(protocol);
            LFFail(error, @"网络服务或代理协议已被停用");
            return NULL;
        }
        return protocol;
    }
    LFFail(error, @"记录中的网络服务不在该网络位置");
    return NULL;
}

- (NSDictionary *)configurationFor:(NSDictionary *)network requireEnabled:(BOOL)enabled error:(NSError **)error {
    SCPreferencesSynchronize(_prefs);
    SCNetworkProtocolRef protocol = [self copyProtocolFor:network requireEnabled:enabled error:error];
    if (!protocol) return nil;
    NSDictionary *values = [(__bridge NSDictionary *)SCNetworkProtocolGetConfiguration(protocol) copy] ?: @{};
    CFRelease(protocol);
    return values;
}

- (BOOL)commit:(NSDictionary *)configuration forNetwork:(NSDictionary *)network error:(NSError **)error {
    if (LFForcedProxies()) return LFFail(error, @"代理设置受管理，无法安全修改");
    SCNetworkProtocolRef protocol = [self copyProtocolFor:network requireEnabled:NO error:error];
    if (!protocol) return NO;
    BOOL staged = SCNetworkProtocolSetConfiguration(protocol, (__bridge CFDictionaryRef)configuration);
    CFRelease(protocol);
    if (!staged) return LFSCError(error, @"暂存服务代理设置");
    return SCPreferencesCommitChanges(_prefs) || LFSCError(error, @"提交服务代理设置");
}

- (BOOL)apply:(NSError **)error {
    return SCPreferencesApplyChanges(_prefs) || LFSCError(error, @"应用服务代理设置");
}
@end

static BOOL LFValidRecord(NSDictionary *record) {
    if (![record isKindOfClass:NSDictionary.class] || ![record[@"version"] isEqual:@1] ||
        !LFIdentifier(record[@"set"]) || !LFIdentifier(record[@"service"]) ||
        !LFInteger(record[@"port"], 1, UINT16_MAX)) return NO;
    NSString *phase = record[@"phase"];
    if (![@[@"prepared", @"applied", @"restoring"] containsObject:phase ?: @""]) return NO;
    if (record[@"previousPort"] && ([phase isEqual:@"applied"] || !LFInteger(record[@"previousPort"], 1, UINT16_MAX))) return NO;
    NSDictionary *original = record[@"original"];
    NSDictionary *progress = record[@"progress"];
    if (![original isKindOfClass:NSDictionary.class] || original.count != 2 ||
        ![progress isKindOfClass:NSDictionary.class] || (progress.count && ![phase isEqual:@"restoring"])) return NO;
    for (NSString *group in LFProtocols()) {
        if (!LFValidGroup(original[group], group)) return NO;
    }
    for (NSString *group in progress) {
        if (![LFProtocols() containsObject:group] || ![@[@"restoredDisk", @"external"] containsObject:progress[group]]) return NO;
    }
    return YES;
}

static BOOL LFWriteData(int file, NSData *data, NSError **error) {
    const unsigned char *cursor = data.bytes;
    size_t remaining = data.length;
    while (remaining) {
        ssize_t written = write(file, cursor, remaining);
        if (written < 0 && errno == EINTR) continue;
        if (written <= 0) return LFFileError(error, @"写入代理恢复记录", written == 0 ? EIO : errno);
        cursor += written;
        remaining -= (size_t)written;
    }
    if (fcntl(file, F_FULLFSYNC) == 0) return YES;
    if (errno != ENOTSUP && errno != EINVAL && errno != ENOTTY) return LFFileError(error, @"同步代理恢复记录", errno);
    return fsync(file) == 0 || LFFileError(error, @"同步代理恢复记录", errno);
}

@implementation LFProxySettings {
    NSURL *_journalURL;
}

- (instancetype)initWithJournalURL:(NSURL *)url {
    if ((self = [super init])) _journalURL = [url copy];
    return self;
}

- (id<LFProxyPreferences>)preferences { return [LFSystemProxyPreferences new]; }
- (uid_t)journalOwner { return 0; }
- (void)waitForPropagation { [NSThread sleepForTimeInterval:0.05]; }

- (BOOL)hasJournal {
    struct stat info;
    if (!_journalURL.isFileURL || !_journalURL.fileSystemRepresentation) return YES;
    return lstat(_journalURL.fileSystemRepresentation, &info) == 0 || errno != ENOENT;
}

- (int)journalDirectoryCreating:(BOOL)create error:(NSError **)error {
    if (!_journalURL.isFileURL || !LFIdentifier(_journalURL.lastPathComponent) || geteuid() != self.journalOwner) {
        LFFail(error, @"恢复记录需要受信任的文件路径和所有者");
        return -1;
    }
    NSURL *parent = _journalURL.URLByDeletingLastPathComponent;
    const int flags = O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC;
    int directory = open(parent.fileSystemRepresentation, flags);
    if (directory < 0 && errno == ENOENT && create) {
        if (![NSFileManager.defaultManager createDirectoryAtURL:parent withIntermediateDirectories:YES
                                                    attributes:@{NSFilePosixPermissions: @0700} error:error]) return -1;
        directory = open(parent.fileSystemRepresentation, flags);
    }
    if (directory < 0) {
        LFFileError(error, @"打开代理恢复目录", errno);
        return -1;
    }
    struct stat info;
    if (fstat(directory, &info) || info.st_uid != self.journalOwner || (info.st_mode & 0022)) {
        close(directory);
        LFFail(error, @"代理恢复目录的所有者或权限不安全");
        return -1;
    }
    return directory;
}

- (NSMutableDictionary *)readJournal:(NSError **)error {
    int directory = [self journalDirectoryCreating:NO error:error];
    if (directory < 0) return nil;
    int file = openat(directory, _journalURL.lastPathComponent.fileSystemRepresentation,
                      O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC);
    int openError = errno;
    close(directory);
    if (file < 0) {
        LFFileError(error, @"打开代理恢复记录", openError);
        return nil;
    }
    struct stat info;
    if (fstat(file, &info) || !S_ISREG(info.st_mode) || info.st_nlink != 1 || info.st_uid != self.journalOwner ||
        (info.st_mode & 07777) != 0600 || info.st_size <= 0 || info.st_size > 1024 * 1024) {
        close(file);
        LFFail(error, @"代理恢复记录的类型、大小、所有者或权限无效");
        return nil;
    }
    NSMutableData *data = [NSMutableData dataWithLength:(NSUInteger)info.st_size];
    size_t offset = 0;
    while (offset < data.length) {
        ssize_t count = read(file, (char *)data.mutableBytes + offset, data.length - offset);
        if (count < 0 && errno == EINTR) continue;
        if (count <= 0) {
            LFFileError(error, @"读取代理恢复记录", count == 0 ? EIO : errno);
            close(file);
            return nil;
        }
        offset += (size_t)count;
    }
    close(file);
    NSDictionary *record = [NSPropertyListSerialization propertyListWithData:data options:NSPropertyListImmutable
                                                                       format:NULL error:error];
    if (!record) return nil;
    if (!LFValidRecord(record)) {
        LFFail(error, @"代理恢复记录损坏或版本不受支持");
        return nil;
    }
    return [record mutableCopy];
}

- (BOOL)saveJournal:(NSDictionary *)record error:(NSError **)error {
    NSData *data = [NSPropertyListSerialization dataWithPropertyList:record format:NSPropertyListBinaryFormat_v1_0
                                                              options:0 error:error];
    if (!data) return NO;
    if (data.length > 1024 * 1024) return LFFail(error, @"代理恢复记录过大");
    int directory = [self journalDirectoryCreating:YES error:error];
    if (directory < 0) return NO;
    NSString *temporary = [@".proxy-" stringByAppendingString:NSUUID.UUID.UUIDString];
    const char *name = temporary.fileSystemRepresentation;
    int file = openat(directory, name, O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC | O_NOFOLLOW, 0600);
    BOOL ok = file >= 0;
    if (!ok) LFFileError(error, @"创建代理恢复记录", errno);
    if (ok && fchmod(file, 0600)) ok = LFFileError(error, @"保护代理恢复记录", errno);
    if (ok) ok = LFWriteData(file, data, error);
    if (file >= 0 && close(file) && ok) ok = LFFileError(error, @"关闭代理恢复记录", errno);
    if (ok && renameat(directory, name, directory, _journalURL.lastPathComponent.fileSystemRepresentation)) {
        ok = LFFileError(error, @"替换代理恢复记录", errno);
    }
    if (ok && fsync(directory)) ok = LFFileError(error, @"同步代理恢复目录", errno);
    if (!ok && file >= 0) unlinkat(directory, name, 0);
    close(directory);
    return ok;
}

- (BOOL)removeJournal:(NSError **)error {
    int directory = [self journalDirectoryCreating:NO error:error];
    if (directory < 0) return NO;
    BOOL removed = unlinkat(directory, _journalURL.lastPathComponent.fileSystemRepresentation, 0) == 0;
    BOOL ok = (removed && fsync(directory) == 0) || LFFileError(error, @"清除代理恢复记录", errno);
    close(directory);
    return ok;
}

static BOOL LFActive(NSDictionary *state, NSDictionary *network, BOOL *active, NSError **error) {
    NSArray *primaries = state[@"primaries"];
    BOOL sameSet = [network[@"set"] isEqual:state[@"set"]];
    BOOL primary = [primaries containsObject:network[@"service"]];
    if ((sameSet && !primaries.count) || (primary && primaries.count != 1)) {
        return LFFail(error, @"无法唯一确认主用网络服务");
    }
    *active = primary;
    return YES;
}

static BOOL LFCanEnable(NSDictionary *state, NSDictionary *network, NSDictionary *configuration, NSError **error) {
    if (![state[@"set"] isEqual:network[@"set"]] || ![state[@"primaries"] isEqual:@[network[@"service"]]]) {
        return LFFail(error, @"主用网络位置或服务已变化");
    }
    if ([state[@"restricted"] boolValue]) return LFFail(error, @"代理设置受策略限制");
    if (LFAutomatic(configuration)) return LFFail(error, @"当前服务启用了 PAC 或 WPAD");
    for (NSDictionary *view in state[@"effective"]) {
        if (LFAutomatic(view)) return LFFail(error, @"生效代理启用了 PAC 或 WPAD");
    }
    return YES;
}

- (BOOL)verify:(NSDictionary *)record preferences:(id<LFProxyPreferences>)prefs
     restoring:(BOOL)restoring error:(NSError **)error {
    NSDictionary *state = [prefs networkState:error];
    if (!state) return NO;
    BOOL active;
    if (!LFActive(state, record, &active, error)) return NO;
    NSDictionary *configuration = [prefs configurationFor:record requireEnabled:!restoring error:error];
    if (!configuration) return NO;
    if (!restoring && !LFCanEnable(state, record, configuration, error)) return NO;
    for (NSString *group in LFProtocols()) {
        NSDictionary *disk = LFGroup(configuration, group);
        NSDictionary *expected = restoring ? record[@"original"][group] : LFTarget(group, record[@"port"]);
        if (restoring && [record[@"progress"][group] isEqual:@"external"]) expected = disk;
        if (![disk isEqual:expected]) {
            return LFFail(error, [NSString stringWithFormat:@"%@ 持久设置与恢复记录不符", group]);
        }
        if (active) {
            for (NSDictionary *view in state[@"effective"]) {
                if (!LFEffectiveMatches(view, group, expected)) {
                    return LFFail(error, [NSString stringWithFormat:@"%@ 生效设置与持久设置不符", group]);
                }
            }
        }
    }
    return YES;
}

- (BOOL)waitForRecord:(NSDictionary *)record preferences:(id<LFProxyPreferences>)prefs
            restoring:(BOOL)restoring error:(NSError **)error {
    for (int attempt = 0; attempt < 40; attempt++) {
        if (attempt) [self waitForPropagation];
        NSError *readError = nil;
        if ([self verify:record preferences:prefs restoring:restoring error:&readError]) return YES;
        if (attempt == 39 && error) *error = readError;
    }
    return NO;
}

static BOOL LFOwned(NSDictionary *values, NSString *group, NSDictionary *record) {
    if ([values isEqual:LFTarget(group, record[@"port"])]) return YES;
    return record[@"previousPort"] && [values isEqual:LFTarget(group, record[@"previousPort"])];
}

- (BOOL)restoreRecord:(NSMutableDictionary *)record preferences:(id<LFProxyPreferences>)prefs error:(NSError **)error {
    NSDictionary *state = [prefs networkState:error];
    if (!state) return NO;
    BOOL active;
    if (!LFActive(state, record, &active, error)) return NO;
    NSDictionary *configuration = [prefs configurationFor:record requireEnabled:NO error:error];
    if (!configuration) return NO;
    NSMutableDictionary *updated = [configuration mutableCopy];
    NSMutableDictionary *progress = [record[@"progress"] mutableCopy];
    NSMutableArray *writeGroups = [NSMutableArray array];
    BOOL needsApply = NO;
    BOOL unknownLiveValue = NO;
    for (NSString *group in LFProtocols()) {
        NSDictionary *disk = LFGroup(configuration, group);
        NSDictionary *original = record[@"original"][group];
        if (![progress[group] isEqual:@"external"]) {
            if ([disk isEqual:original]) {
                progress[group] = @"restoredDisk";
            } else if (progress[group] || !LFOwned(disk, group, record)) {
                progress[group] = @"external";
            } else {
                LFReplaceGroup(updated, group, original);
                [writeGroups addObject:group];
            }
        }
        NSDictionary *destination = LFGroup(updated, group);
        if (!active) continue;
        for (NSDictionary *view in state[@"effective"]) {
            if (LFEffectiveMatches(view, group, destination)) continue;
            needsApply = YES;
            if (!LFOwned(LFGroup(view, group), group, record) && !LFEffectiveMatches(view, group, original)) {
                unknownLiveValue = YES;
            }
        }
    }
    record[@"phase"] = @"restoring";
    record[@"progress"] = progress;
    if (![self saveJournal:record error:error]) return NO;
    if ((writeGroups.count || needsApply) && [state[@"restricted"] boolValue]) {
        return LFFail(error, @"代理设置受策略限制，恢复记录已保留");
    }
    if (unknownLiveValue) return LFFail(error, @"生效代理由外部更改，无法安全应用，恢复记录已保留");
    if (writeGroups.count) {
        if (![prefs commit:updated forNetwork:record error:error]) return NO;
        for (NSString *group in writeGroups) progress[group] = @"restoredDisk";
        if (![self saveJournal:record error:error]) return NO;
    }
    if ((writeGroups.count || needsApply) && ![prefs apply:error]) return NO;
    if (![self waitForRecord:record preferences:prefs restoring:YES error:error]) return NO;
    if (![self removeJournal:error]) return NO;
    NSArray *conflicts = [[progress allKeysForObject:@"external"] sortedArrayUsingSelector:@selector(compare:)];
    return !conflicts.count || LFFail(error, [NSString stringWithFormat:@"已保留外部更改的 %@ 代理设置",
                                              [conflicts componentsJoinedByString:@"、"]]);
}

- (BOOL)enableLocked:(id<LFProxyPreferences>)prefs port:(uint16_t)port error:(NSError **)error {
    NSMutableDictionary *record = nil;
    if (self.hasJournal) {
        record = [self readJournal:error];
        if (!record) return NO;
        if (![record[@"phase"] isEqual:@"applied"]) return LFFail(error, @"已有待恢复的系统代理记录");
        if (![self verify:record preferences:prefs restoring:NO error:error]) return NO;
        if ([record[@"port"] isEqual:@(port)]) return YES;
    }
    NSDictionary *state = [prefs networkState:error];
    if (!state) return NO;
    NSArray *primaries = state[@"primaries"];
    if (primaries.count != 1) return LFFail(error, @"无法唯一确认 IPv4/IPv6 主用网络服务");
    if (!record) {
        record = [@{@"version": @1, @"set": state[@"set"], @"service": primaries.firstObject,
                    @"progress": @{}} mutableCopy];
    }
    NSDictionary *configuration = [prefs configurationFor:record requireEnabled:YES error:error];
    if (!configuration || !LFCanEnable(state, record, configuration, error)) return NO;
    NSMutableDictionary *original = [NSMutableDictionary dictionary];
    NSMutableDictionary *updated = [configuration mutableCopy];
    for (NSString *group in LFProtocols()) {
        NSDictionary *disk = LFGroup(configuration, group);
        if (!LFValidGroup(disk, group)) return LFFail(error, @"现有手动代理无法安全备份");
        if (record[@"port"] && ![disk isEqual:LFTarget(group, record[@"port"])]) {
            return LFFail(error, @"当前代理已由外部更改");
        }
        for (NSDictionary *view in state[@"effective"]) {
            if (!LFEffectiveMatches(view, group, disk)) return LFFail(error, @"持久代理和生效代理不一致");
        }
        original[group] = disk;
        LFReplaceGroup(updated, group, LFTarget(group, @(port)));
    }
    if (!record[@"original"]) record[@"original"] = original;
    record[@"previousPort"] = record[@"port"];
    record[@"port"] = @(port);
    record[@"phase"] = @"prepared";
    if (![self saveJournal:record error:error]) return NO;
    NSError *failure = nil;
    if ([prefs commit:updated forNetwork:record error:&failure] && [prefs apply:&failure] &&
        [self waitForRecord:record preferences:prefs restoring:NO error:&failure]) {
        NSMutableDictionary *applied = [record mutableCopy];
        applied[@"phase"] = @"applied";
        [applied removeObjectForKey:@"previousPort"];
        if ([self saveJournal:applied error:&failure]) return YES;
    }
    NSError *recovery = nil;
    if (![self restoreRecord:record preferences:prefs error:&recovery]) {
        return LFFail(error, [NSString stringWithFormat:@"%@。%@", failure.localizedDescription, recovery.localizedDescription]);
    }
    if (error) *error = failure;
    return NO;
}

- (BOOL)enablePort:(uint16_t)port error:(NSError **)error {
    if (!port) return LFFail(error, @"系统代理端口必须大于零");
    id<LFProxyPreferences> prefs = self.preferences;
    if (![prefs lock:error]) return NO;
    @try {
        return [self enableLocked:prefs port:port error:error];
    } @finally {
        [prefs unlock];
    }
}

- (BOOL)restore:(NSError **)error {
    if (!self.hasJournal) return YES;
    id<LFProxyPreferences> prefs = self.preferences;
    if (![prefs lock:error]) return NO;
    @try {
        if (!self.hasJournal) return YES;
        NSMutableDictionary *record = [self readJournal:error];
        return record && [self restoreRecord:record preferences:prefs error:error];
    } @finally {
        [prefs unlock];
    }
}

- (BOOL)isApplied:(NSError **)error {
    if (error) *error = nil;
    if (!self.hasJournal) return NO;
    id<LFProxyPreferences> prefs = self.preferences;
    if (![prefs lock:error]) return NO;
    @try {
        if (!self.hasJournal) return NO;
        NSDictionary *record = [self readJournal:error];
        if (!record) return NO;
        if (![record[@"phase"] isEqual:@"applied"]) return LFFail(error, @"系统代理操作尚未核验或正在恢复");
        return [self verify:record preferences:prefs restoring:NO error:error];
    } @finally {
        [prefs unlock];
    }
}
@end
