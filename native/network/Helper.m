#import "ProxySettings.h"
#import "Tunnel.h"

#import <Foundation/Foundation.h>
#import <SystemConfiguration/SystemConfiguration.h>
#import <dispatch/dispatch.h>
#import <xpc/xpc.h>

#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <string.h>
#include <sys/acl.h>
#include <sys/file.h>
#include <sys/stat.h>
#include <sysexits.h>
#include <unistd.h>

#ifndef LF_DAEMON_REQUIREMENT
#error "Define LF_DAEMON_REQUIREMENT as the signed daemon's code signing requirement string"
#endif
_Static_assert(sizeof("" LF_DAEMON_REQUIREMENT) > 1, "LF_DAEMON_REQUIREMENT must not be empty");

static NSString *const LFJournalDirectory = @"/Library/Application Support/dev.luzeflow.network";
static NSString *const LFErrorDomain = @"dev.luzeflow.network";

static NSError *LFError(NSInteger code, NSString *message) {
    return [NSError errorWithDomain:LFErrorDomain code:code
                           userInfo:@{NSLocalizedDescriptionKey: message}];
}

static BOOL LFConflict(NSError *error) {
    return ([error.domain isEqual:LFErrorDomain] && error.code == 409) ||
           ([error.domain isEqual:LFTunnelErrorDomain] && error.code == LFTunnelErrorConflict);
}

static BOOL LFTrustedDirectory(int descriptor) {
    struct stat info;
    if (fstat(descriptor, &info) < 0 || !S_ISDIR(info.st_mode) || info.st_uid != 0 ||
        (info.st_mode & (S_IWGRP | S_IWOTH))) return NO;

    acl_t acl = acl_get_fd_np(descriptor, ACL_TYPE_EXTENDED);
    if (!acl) return errno == ENOENT;
    const acl_permset_mask_t writes = ACL_ADD_FILE | ACL_ADD_SUBDIRECTORY | ACL_DELETE |
        ACL_DELETE_CHILD | ACL_WRITE_ATTRIBUTES | ACL_WRITE_EXTATTRIBUTES | ACL_WRITE_SECURITY |
        ACL_CHANGE_OWNER;
    BOOL trusted = YES;
    acl_entry_t entry;
    int cursor = ACL_FIRST_ENTRY;
    while (acl_get_entry(acl, cursor, &entry) == 0) {
        acl_tag_t tag;
        acl_permset_mask_t mask;
        if (acl_get_tag_type(entry, &tag) < 0 || acl_get_permset_mask_np(entry, &mask) < 0 ||
            (tag != ACL_EXTENDED_DENY && (mask & writes))) {
            trusted = NO;
            break;
        }
        cursor = ACL_NEXT_ENTRY;
    }
    acl_free(acl);
    return trusted;
}

static int LFLockJournalDirectory(void) {
    const int flags = O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC;
    int directory = open("/", flags);
    NSArray<NSString *> *components = LFJournalDirectory.pathComponents;
    for (NSUInteger index = 1; directory >= 0; ++index) {
        if (!LFTrustedDirectory(directory)) {
            close(directory);
            errno = EPERM;
            return -1;
        }
        if (index == components.count) break;
        const char *name = components[index].fileSystemRepresentation;
        if (index == components.count - 1 && mkdirat(directory, name, 0700) < 0 && errno != EEXIST) {
            int error = errno;
            close(directory);
            errno = error;
            return -1;
        }
        int child = openat(directory, name, flags);
        int error = errno;
        close(directory);
        directory = child;
        if (directory < 0) errno = error;
    }
    if (directory >= 0 && flock(directory, LOCK_EX | LOCK_NB) < 0) {
        int error = errno;
        close(directory);
        errno = error;
        return -1;
    }
    return directory;
}

typedef NS_ENUM(NSUInteger, LFAction) {
    LFInvalid, LFStatus, LFEnableProxy, LFDisableProxy, LFPrepareTun, LFActivateTun,
    LFWithdrawTun, LFDisableTun
};

static LFAction LFParseRequest(xpc_object_t request, uint16_t *port) {
    static const char *const names[] = {
        [LFStatus] = "status", [LFEnableProxy] = "enableProxy", [LFDisableProxy] = "disableProxy",
        [LFPrepareTun] = "prepareTun", [LFActivateTun] = "activateTun",
        [LFWithdrawTun] = "withdrawTun", [LFDisableTun] = "disableTun"
    };
    xpc_object_t value = xpc_dictionary_get_value(request, "action");
    if (!value || xpc_get_type(value) != XPC_TYPE_STRING) return LFInvalid;
    size_t length = xpc_string_get_length(value);
    const char *name = xpc_string_get_string_ptr(value);
    for (LFAction action = LFStatus; action <= LFDisableTun; ++action) {
        if (length != strlen(names[action]) || memcmp(name, names[action], length)) continue;
        size_t count = xpc_dictionary_get_count(request);
        if (action != LFEnableProxy) return count == 1 ? action : LFInvalid;
        xpc_object_t number = xpc_dictionary_get_value(request, "port");
        if (count != 2 || !number || xpc_get_type(number) != XPC_TYPE_UINT64) return LFInvalid;
        uint64_t rawPort = xpc_uint64_get_value(number);
        if (!rawPort || rawPort > UINT16_MAX) return LFInvalid;
        *port = (uint16_t)rawPort;
        return action;
    }
    return LFInvalid;
}

typedef NS_ENUM(NSUInteger, LFPhase) {
    LFOff, LFPrepared, LFActive, LFRestorePending, LFWithdrawPending, LFJournalMissing
};

@interface LFResourceStatus : NSObject
@property(nonatomic) LFPhase phase;
@property(nonatomic, copy) NSString *message;
- (NSDictionary *)snapshot;
@end

@implementation LFResourceStatus
- (NSDictionary *)snapshot {
    NSString *state = @"recoveryRequired";
    if (_phase == LFOff) state = @"off";
    if (_phase == LFActive) state = @"on";
    return @{@"state": state, @"message": _message ?: NSNull.null};
}
@end

@interface LFNetworkSession : NSObject
- (instancetype)initWithProxy:(LFProxySettings *)proxy tunnel:(LFTunnel *)tunnel;
- (BOOL)recover;
- (void)monitor;
- (void)accept:(xpc_connection_t)peer queue:(dispatch_queue_t)queue;
@end

@implementation LFNetworkSession {
    LFProxySettings *_proxy;
    LFTunnel *_tunnel;
    LFResourceStatus *_proxyStatus;
    LFResourceStatus *_tunStatus;
    xpc_connection_t _owner;
    uid_t _ownerUID;
}

- (instancetype)initWithProxy:(LFProxySettings *)proxy tunnel:(LFTunnel *)tunnel {
    if ((self = [super init])) {
        _proxy = proxy;
        _tunnel = tunnel;
        _proxyStatus = [LFResourceStatus new];
        _tunStatus = [LFResourceStatus new];
    }
    return self;
}

- (uid_t)consoleUID {
    uid_t uid = (uid_t)-1;
    NSString *name = CFBridgingRelease(SCDynamicStoreCopyConsoleUser(NULL, &uid, NULL));
    if (!name.length || [name isEqual:@"loginwindow"] || [name isEqual:@"_mbsetupuser"] || !uid) {
        return (uid_t)-1;
    }
    return uid;
}

- (BOOL)hasJournal:(LFResourceStatus *)resource {
    return resource == _tunStatus ? _tunnel.hasJournal : _proxy.hasJournal;
}

- (BOOL)hasResources:(LFResourceStatus *)resource {
    return [self hasJournal:resource] || (resource == _tunStatus && _tunnel.descriptor >= 0);
}

- (NSError *)restore:(LFResourceStatus *)resource after:(NSError *)cause {
    BOOL hadJournal = [self hasJournal:resource];
    if (!hadJournal && (resource.phase == LFActive || resource.phase == LFJournalMissing)) {
        resource.phase = LFJournalMissing;
        resource.message = @"活动资源缺少恢复记录，无法核验原状态。";
        return LFError(500, resource.message);
    }
    NSError *error = nil;
    BOOL restored = resource == _tunStatus ? [_tunnel restore:&error] : [_proxy restore:&error];
    BOOL remains = [self hasResources:resource];
    if (restored && !remains) {
        resource.phase = LFOff;
        resource.message = cause.localizedDescription;
        return cause;
    }
    BOOL externalProxy = resource == _proxyStatus && !restored && hadJournal && !remains;
    resource.phase = externalProxy ? LFOff : LFRestorePending;
    NSString *message = error.localizedDescription ?: @"仍有资源待恢复或核验。";
    if (cause) message = [NSString stringWithFormat:@"%@\n%@", cause.localizedDescription, message];
    resource.message = message;
    return LFError(externalProxy || LFConflict(cause) || LFConflict(error) ? 409 : 500, message);
}

- (BOOL)recover {
    NSError *proxyError = [self restore:_proxyStatus after:nil];
    NSError *tunError = [self restore:_tunStatus after:nil];
    if (proxyError) NSLog(@"系统代理恢复：%@", proxyError.localizedDescription);
    if (tunError) NSLog(@"TUN 恢复：%@", tunError.localizedDescription);
    return !proxyError && !tunError;
}

- (NSError *)withdrawAfter:(NSError *)cause {
    NSError *error = nil;
    if (![_tunnel withdraw:&error]) {
        error = error ?: LFError(500, @"无法核验 TUN 路由撤回。");
        _tunStatus.phase = LFWithdrawPending;
        _tunStatus.message = error.localizedDescription;
        return error;
    }
    BOOL prepared = [self hasResources:_tunStatus];
    _tunStatus.phase = prepared ? LFPrepared : LFOff;
    _tunStatus.message = cause.localizedDescription ?: (prepared ? @"路由已撤回，等待释放 TUN 设备。" : nil);
    return cause;
}

- (void)disconnect:(xpc_connection_t)peer {
    xpc_connection_cancel(peer);
    if (_owner != peer) return;
    _owner = nil;
    [self recover];
}

- (void)expireOwnerForUID:(uid_t)uid {
    if (_owner && (uid != _ownerUID || xpc_connection_get_euid(_owner) != _ownerUID)) {
        [self disconnect:_owner];
    }
}

- (void)checkActiveResources {
    NSError *error = nil;
    if (_proxyStatus.phase == LFActive && (!_proxy.hasJournal || ![_proxy isApplied:&error])) {
        [self restore:_proxyStatus after:error ?: LFError(500, @"系统代理生效设置已改变。")];
    }
    error = nil;
    if (_tunStatus.phase == LFActive && (!_tunnel.hasJournal || ![_tunnel isApplied:&error])) {
        if (!_tunnel.hasJournal) {
            [self restore:_tunStatus after:nil];
        } else {
            [self withdrawAfter:error ?: LFError(500, @"TUN 路由或接口已改变。")];
        }
    }
}

- (void)monitor {
    [self expireOwnerForUID:self.consoleUID];
    for (LFResourceStatus *resource in @[_proxyStatus, _tunStatus]) {
        if (resource.phase == LFRestorePending ||
            (resource.phase == LFJournalMissing && [self hasJournal:resource])) {
            [self restore:resource after:nil];
        }
    }
    if (_tunStatus.phase == LFWithdrawPending) [self withdrawAfter:nil];
    [self checkActiveResources];
}

- (NSError *)failed:(LFResourceStatus *)resource error:(NSError *)error {
    error = error ?: LFError(500, @"网络操作未通过核验。");
    if ([self hasResources:resource]) return [self restore:resource after:error];
    resource.phase = LFOff;
    resource.message = error.localizedDescription;
    return error;
}

- (NSError *)perform:(LFAction)action port:(uint16_t)port reply:(xpc_object_t)reply {
    NSError *error = nil;
    switch (action) {
        case LFStatus:
            [self checkActiveResources];
            return nil;
        case LFEnableProxy:
            if (_proxyStatus.phase != LFOff && _proxyStatus.phase != LFActive) {
                return LFError(409, _proxyStatus.message ?: @"请先恢复系统代理。");
            }
            if (![_proxy enablePort:port error:&error] || !_proxy.hasJournal || ![_proxy isApplied:&error]) {
                return [self failed:_proxyStatus error:error];
            }
            _proxyStatus.phase = LFActive;
            _proxyStatus.message = nil;
            return nil;
        case LFDisableProxy:
            return [self restore:_proxyStatus after:nil];
        case LFPrepareTun: {
            if (_tunStatus.phase != LFOff || [self hasResources:_tunStatus]) {
                return LFError(409, @"TUN 设备已分配或仍待恢复。");
            }
            if (![_tunnel prepare:&error] || !_tunnel.hasJournal || _tunnel.descriptor < 0 ||
                !_tunnel.device.length || !_tunnel.uplink.length) {
                return [self failed:_tunStatus error:error];
            }
            xpc_object_t attachment = xpc_fd_create(_tunnel.descriptor);
            if (!attachment) return [self failed:_tunStatus error:LFError(500, @"无法移交 TUN 描述符。")];
            xpc_dictionary_set_value(reply, "fd", attachment);
            _tunStatus.phase = LFPrepared;
            _tunStatus.message = @"TUN 设备已准备，等待内核就绪后启用路由。";
            return nil;
        }
        case LFActivateTun:
            if (_tunStatus.phase != LFPrepared) return LFError(409, @"当前会话没有准备好的 TUN 设备。");
            if (![_tunnel activate:&error] || !_tunnel.hasJournal || ![_tunnel isApplied:&error]) {
                return [self failed:_tunStatus error:error];
            }
            _tunStatus.phase = LFActive;
            _tunStatus.message = nil;
            return nil;
        case LFWithdrawTun:
            return [self withdrawAfter:nil];
        case LFDisableTun:
            return [self restore:_tunStatus after:nil];
        case LFInvalid:
            return LFError(400, @"未知的网络操作或参数无效。");
    }
}

- (void)receive:(xpc_object_t)request from:(xpc_connection_t)peer {
    uid_t uid = self.consoleUID;
    [self expireOwnerForUID:uid];
    if (uid == (uid_t)-1 || uid != xpc_connection_get_euid(peer)) {
        [self disconnect:peer];
        return;
    }
    xpc_object_t reply = xpc_dictionary_create_reply(request);
    if (!reply) {
        [self disconnect:peer];
        return;
    }
    BOOL overlap = _owner && _owner != peer;
    uint16_t port = 0;
    LFAction action = LFParseRequest(request, &port);
    NSError *error = nil;
    if (overlap) {
        error = LFError(409, @"另一个工作台会话正在使用网络服务。");
    } else {
        if (!_owner && action != LFInvalid) {
            _owner = peer;
            _ownerUID = uid;
        }
        error = [self perform:action port:port reply:reply];
    }
    if (self.consoleUID != uid || xpc_connection_get_euid(peer) != uid) {
        [self disconnect:peer];
        return;
    }

    NSDictionary *unavailable = @{@"state": @"recoveryRequired", @"message": @"无法核验其他会话的状态。"};
    NSMutableDictionary *result = [@{
        @"success": @(!error), @"conflict": @(LFConflict(error)), @"message": error.localizedDescription ?: NSNull.null,
        @"systemProxy": overlap ? unavailable : _proxyStatus.snapshot,
        @"tun": overlap ? unavailable : _tunStatus.snapshot
    } mutableCopy];
    if (!error && action == LFPrepareTun) {
        result[@"device"] = _tunnel.device;
        result[@"uplink"] = _tunnel.uplink;
        result[@"ipv6"] = @(_tunnel.usesIPv6);
    }
    NSData *json = [NSJSONSerialization dataWithJSONObject:result options:0 error:NULL];
    if (!json.length) {
        [self disconnect:peer];
        return;
    }
    xpc_dictionary_set_data(reply, "json", json.bytes, json.length);
    xpc_connection_send_message(peer, reply);
}

- (void)accept:(xpc_connection_t)peer queue:(dispatch_queue_t)queue {
    if (xpc_connection_set_peer_code_signing_requirement(peer, LF_DAEMON_REQUIREMENT) != 0) {
        xpc_connection_cancel(peer);
        return;
    }
    xpc_connection_set_target_queue(peer, queue);
    __weak xpc_connection_t weakPeer = peer;
    xpc_connection_set_event_handler(peer, ^(xpc_object_t event) {
        @autoreleasepool {
            xpc_connection_t current = weakPeer;
            if (!current) return;
            if (xpc_get_type(event) == XPC_TYPE_DICTIONARY) {
                [self receive:event from:current];
            } else {
                [self disconnect:current];
            }
        }
    });
    xpc_connection_activate(peer);
}
@end

static int LFServe(LFNetworkSession *session) {
    dispatch_queue_t queue = dispatch_get_main_queue();
    static xpc_connection_t listener;
    listener = xpc_connection_create_mach_service("dev.luzeflow.network", queue,
                                                  XPC_CONNECTION_MACH_SERVICE_LISTENER);
    if (!listener) return EX_UNAVAILABLE;
    xpc_connection_set_event_handler(listener, ^(xpc_object_t event) {
        if (xpc_get_type(event) == XPC_TYPE_CONNECTION) {
            [session accept:event queue:queue];
        } else {
            [session recover];
            exit(EX_UNAVAILABLE);
        }
    });
    static dispatch_source_t timer;
    timer = dispatch_source_create(DISPATCH_SOURCE_TYPE_TIMER, 0, 0, queue);
    dispatch_source_set_timer(timer, dispatch_time(DISPATCH_TIME_NOW, 2 * NSEC_PER_SEC),
                              2 * NSEC_PER_SEC, NSEC_PER_MSEC * 200);
    dispatch_source_set_event_handler(timer, ^{ @autoreleasepool { [session monitor]; } });
    dispatch_activate(timer);

    static dispatch_source_t stop;
    signal(SIGTERM, SIG_IGN);
    stop = dispatch_source_create(DISPATCH_SOURCE_TYPE_SIGNAL, SIGTERM, 0, queue);
    dispatch_source_set_event_handler(stop, ^{ exit([session recover] ? EX_OK : EX_TEMPFAIL); });
    dispatch_activate(stop);
    xpc_connection_activate(listener);
    dispatch_main();
}

int main(int argc, const char *argv[]) {
    @autoreleasepool {
        BOOL recoverOnly = argc == 2 && strcmp(argv[1], "--recover") == 0;
        if (argc != 1 && !recoverOnly) return EX_USAGE;
        if (geteuid() != 0) return EX_NOPERM;
        umask(0077);
        int directory = LFLockJournalDirectory();
        if (directory < 0) {
            perror("dev.luzeflow.network journal lock");
            return EX_TEMPFAIL;
        }
        NSURL *base = [NSURL fileURLWithPath:LFJournalDirectory isDirectory:YES];
        LFProxySettings *proxy = [[LFProxySettings alloc]
            initWithJournalURL:[base URLByAppendingPathComponent:@"system-proxy.plist"]];
        LFTunnel *tunnel = [[LFTunnel alloc] initWithJournalURL:[base URLByAppendingPathComponent:@"tun.plist"]];
        LFNetworkSession *session = [[LFNetworkSession alloc] initWithProxy:proxy tunnel:tunnel];
        BOOL clean = [session recover];
        int result = recoverOnly ? (clean ? EX_OK : EX_TEMPFAIL) : LFServe(session);
        close(directory);
        return result;
    }
}
