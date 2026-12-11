#import "Tunnel.h"

#import <SystemConfiguration/SystemConfiguration.h>
#import <arpa/inet.h>
#import <fcntl.h>
#import <ifaddrs.h>
#import <net/if.h>
#import <net/if_dl.h>
#import <net/if_utun.h>
#import <net/route.h>
#import <netinet/in.h>
#import <netinet6/in6_var.h>
#import <poll.h>
#import <sys/file.h>
#import <sys/ioctl.h>
#import <sys/kern_control.h>
#import <sys/socket.h>
#import <sys/sockio.h>
#import <sys/stat.h>
#import <sys/sys_domain.h>
#import <sys/sysctl.h>
#import <unistd.h>

NSErrorDomain const LFTunnelErrorDomain = @"LFTunnel";

static NSString *const LFLocal4 = @"198.18.0.1";
static NSString *const LFLocal6 = @"fdfe:dcba:9876::1";
static const int LFMTU = 1500;

static BOOL LFFail(NSError **error, LFTunnelError code, NSString *message) {
    if (error) *error = [NSError errorWithDomain:LFTunnelErrorDomain code:code
                                        userInfo:@{NSLocalizedDescriptionKey: message}];
    return NO;
}

static BOOL LFSystemError(NSError **error, NSString *operation, int number) {
    return LFFail(error, LFTunnelErrorSystem,
                  [NSString stringWithFormat:@"%@ (%s)", operation, strerror(number)]);
}

static BOOL LFRecovery(NSError **error, NSString *resource, NSError *cause) {
    NSMutableDictionary *info = [@{NSLocalizedDescriptionKey: resource} mutableCopy];
    if (cause) {
        info[NSUnderlyingErrorKey] = cause;
        info[NSLocalizedDescriptionKey] = [resource stringByAppendingFormat:@" — %@", cause.localizedDescription];
    }
    if (error) *error = [NSError errorWithDomain:LFTunnelErrorDomain
                                            code:LFTunnelErrorRecoveryRequired userInfo:info];
    return NO;
}

static int LFUnit(NSString *name) {
    if (![name isKindOfClass:NSString.class] || ![name hasPrefix:@"utun"]) return -1;
    NSInteger unit = [[name substringFromIndex:4] integerValue];
    if (unit < 0 || unit > 4095 || ![name isEqual:[NSString stringWithFormat:@"utun%ld", (long)unit]]) return -1;
    return (int)unit;
}

static NSData *LFIP(NSString *text) {
    uint8_t bytes[16];
    if (!text.length) return nil;
    if (inet_pton(AF_INET, text.UTF8String, bytes) == 1) return [NSData dataWithBytes:bytes length:4];
    if (inet_pton(AF_INET6, text.UTF8String, bytes) == 1) return [NSData dataWithBytes:bytes length:16];
    return nil;
}

static BOOL LFContains(NSString *network, NSUInteger prefix, NSString *address) {
    NSData *net = LFIP(network), *ip = LFIP(address);
    if (!net || net.length != ip.length || prefix > net.length * 8) return NO;
    const uint8_t *left = net.bytes, *right = ip.bytes;
    NSUInteger count = prefix / 8, bits = prefix % 8;
    return !memcmp(left, right, count) && (!bits || ((left[count] ^ right[count]) >> (8 - bits)) == 0);
}

static BOOL LFOverlapsPool(NSString *address, NSUInteger prefix) {
    BOOL v4 = LFIP(address).length == 4;
    return LFContains(v4 ? LFLocal4 : LFLocal6, MIN(prefix, v4 ? 30u : 126u), address);
}

static struct sockaddr_in LFInet4(NSString *ip) {
    struct sockaddr_in addr = {.sin_len = sizeof(addr), .sin_family = AF_INET};
    inet_pton(AF_INET, ip.UTF8String, &addr.sin_addr);
    return addr;
}

static struct sockaddr_in6 LFInet6(NSString *ip) {
    struct sockaddr_in6 addr = {.sin6_len = sizeof(addr), .sin6_family = AF_INET6};
    inet_pton(AF_INET6, ip.UTF8String, &addr.sin6_addr);
    return addr;
}

static NSString *LFAddress(const struct sockaddr *addr) {
    if (!addr) return nil;
    char text[INET6_ADDRSTRLEN];
    if (addr->sa_family == AF_INET && addr->sa_len >= sizeof(struct sockaddr_in)) {
        if (inet_ntop(AF_INET, &((const struct sockaddr_in *)addr)->sin_addr, text, sizeof(text))) {
            return @(text);
        }
    } else if (addr->sa_family == AF_INET6 && addr->sa_len >= sizeof(struct sockaddr_in6)) {
        struct in6_addr ip = ((const struct sockaddr_in6 *)addr)->sin6_addr;
        if (IN6_IS_ADDR_LINKLOCAL(&ip) || IN6_IS_ADDR_MC_LINKLOCAL(&ip)) ip.s6_addr[2] = ip.s6_addr[3] = 0;
        if (inet_ntop(AF_INET6, &ip, text, sizeof(text))) return @(text);
    }
    return nil;
}

static int LFPrefix(const struct sockaddr *mask, int family) {
    if (!mask) return -1;
    NSUInteger start = family == AF_INET ? offsetof(struct sockaddr_in, sin_addr)
                                          : offsetof(struct sockaddr_in6, sin6_addr);
    NSUInteger width = family == AF_INET ? 4 : 16;
    const uint8_t *bytes = (const uint8_t *)mask;
    int prefix = 0;
    BOOL ended = NO;
    for (NSUInteger offset = 0; offset < width; offset++) {
        uint8_t value = start + offset < mask->sa_len ? bytes[start + offset] : 0;
        for (int bit = 7; bit >= 0; bit--) {
            if (!(value & (1u << bit))) ended = YES;
            else if (ended) return -1;
            else prefix++;
        }
    }
    return prefix;
}

static NSString *LFGateway(const struct sockaddr *addr) {
    if (!addr) return nil;
    if (addr->sa_family != AF_LINK) return LFAddress(addr);
    const struct sockaddr_dl *link = (const struct sockaddr_dl *)addr;
    if (link->sdl_len < offsetof(struct sockaddr_dl, sdl_data) ||
        offsetof(struct sockaddr_dl, sdl_data) + link->sdl_nlen + link->sdl_alen > link->sdl_len) return nil;
    NSString *gateway = [NSString stringWithFormat:@"link/%u", link->sdl_index];
    if (!link->sdl_alen) return gateway;
    NSData *mac = [NSData dataWithBytes:LLADDR(link) length:link->sdl_alen];
    return [gateway stringByAppendingFormat:@"/%@", [mac base64EncodedStringWithOptions:0]];
}

static BOOL LFUsable(NSDictionary *route) {
    int flags = [route[@"flags"] intValue];
    return (flags & (RTF_UP | RTF_REJECT | RTF_BLACKHOLE | RTF_CONDEMNED | RTF_DEAD)) == RTF_UP;
}

static BOOL LFScoped(NSDictionary *route) {
    return ([route[@"flags"] intValue] & RTF_IFSCOPE) != 0;
}

static NSArray<NSString *> *LFSplits(NSDictionary *defaults) {
    NSMutableArray *splits = [NSMutableArray array];
    if (defaults[@"4"]) [splits addObjectsFromArray:@[@"0.0.0.0", @"128.0.0.0"]];
    if (defaults[@"6"]) [splits addObjectsFromArray:@[@"::", @"8000::"]];
    return splits;
}

static BOOL LFOwnSplit(NSDictionary *route, NSNumber *index) {
    int flags = [route[@"flags"] intValue];
    return [route[@"index"] isEqual:index] && [route[@"prefix"] intValue] == 1 &&
           LFUsable(route) && (flags & RTF_STATIC) &&
           !(flags & (RTF_IFSCOPE | RTF_HOST | RTF_GATEWAY | RTF_MODIFIED | RTF_WASCLONED)) &&
           [route[@"gateway"] isEqual:[NSString stringWithFormat:@"link/%@", index]];
}

static int LFSocket(int domain, int type, int protocol, NSError **error) {
    int descriptor = socket(domain, type, protocol);
    if (descriptor >= 0 && fcntl(descriptor, F_SETFD, FD_CLOEXEC) == 0) return descriptor;
    int saved = errno;
    if (descriptor >= 0) close(descriptor);
    LFSystemError(error, @"Open close-on-exec network socket", saved);
    return -1;
}

static void LFAppendAddress(NSMutableData *data, const struct sockaddr *addr) {
    [data appendBytes:addr length:addr->sa_len];
    [data increaseLengthBy:(4 - addr->sa_len % 4) % 4];
}

static void LFAppendIP(NSMutableData *data, NSString *ip) {
    if (LFIP(ip).length == 4) {
        struct sockaddr_in addr = LFInet4(ip);
        LFAppendAddress(data, (const struct sockaddr *)&addr);
    } else {
        struct sockaddr_in6 addr = LFInet6(ip);
        LFAppendAddress(data, (const struct sockaddr *)&addr);
    }
}

static int LFRouteRequest(NSString *destination, unsigned index, BOOL add, NSError **error) {
    struct rt_msghdr header = {.rtm_version = RTM_VERSION, .rtm_type = add ? RTM_ADD : RTM_GET,
        .rtm_seq = 1, .rtm_index = (unsigned short)index, .rtm_addrs = RTA_DST,
        .rtm_flags = add ? RTF_UP | RTF_STATIC : (index ? RTF_IFSCOPE : 0)};
    NSMutableData *message = [NSMutableData dataWithLength:sizeof(header)];
    LFAppendIP(message, destination);
    if (add) {
        header.rtm_addrs |= RTA_GATEWAY | RTA_NETMASK | RTA_IFP | RTA_IFA;
        struct sockaddr_dl link = {.sdl_len = sizeof(link), .sdl_family = AF_LINK, .sdl_index = (uint16_t)index};
        LFAppendAddress(message, (const struct sockaddr *)&link);
        BOOL v4 = LFIP(destination).length == 4;
        LFAppendIP(message, v4 ? @"128.0.0.0" : @"8000::");
        LFAppendAddress(message, (const struct sockaddr *)&link);
        LFAppendIP(message, v4 ? LFLocal4 : LFLocal6);
    }
    header.rtm_msglen = (unsigned short)message.length;
    memcpy(message.mutableBytes, &header, sizeof(header));
    int sock = LFSocket(PF_ROUTE, SOCK_RAW, 0, error);
    if (sock < 0) return -1;
    ssize_t count = write(sock, message.bytes, message.length);
    int failure = count < 0 ? errno : (count == header.rtm_msglen ? 0 : EIO);
    int result = -1;
    if (!failure && add) result = (int)index;
    if (!failure && !add) {
        struct pollfd pollFD = {.fd = sock, .events = POLLIN};
        uint64_t deadline = clock_gettime_nsec_np(CLOCK_UPTIME_RAW) + NSEC_PER_SEC;
        uint8_t buffer[UINT16_MAX + 1];
        while (result < 0 && !failure) {
            int64_t remaining = (int64_t)(deadline - clock_gettime_nsec_np(CLOCK_UPTIME_RAW));
            int ready = remaining <= 0 ? 0 : poll(&pollFD, 1, (int)(remaining / NSEC_PER_MSEC + 1));
            if (ready < 0 && errno == EINTR) continue;
            if (ready <= 0) { failure = ready == 0 ? ETIMEDOUT : errno; break; }
            count = read(sock, buffer, sizeof(buffer));
            if (count < 0 && errno == EINTR) continue;
            if (count < 0) { failure = errno; break; }
            if ((size_t)count < sizeof(header)) continue;
            struct rt_msghdr reply;
            memcpy(&reply, buffer, sizeof(reply));
            if (reply.rtm_version != RTM_VERSION || reply.rtm_type != RTM_GET ||
                reply.rtm_pid != getpid() || reply.rtm_seq != header.rtm_seq) continue;
            failure = reply.rtm_errno;
            if (count != reply.rtm_msglen || !reply.rtm_index) failure = EPROTO;
            if (!LFUsable(@{@"flags": @(reply.rtm_flags)})) failure = EHOSTUNREACH;
            if (!failure) result = reply.rtm_index;
        }
    }
    close(sock);
    if (failure) LFSystemError(error, [NSString stringWithFormat:@"%@ %@ (interface %u)",
        add ? @"Add split route" : @"Read effective route", destination, index], failure);
    return result;
}

@implementation LFTunnel {
    NSURL *_journalURL;
    int _directory;
    int _descriptor;
    NSMutableDictionary *_record;
}

- (instancetype)initWithJournalURL:(NSURL *)url {
    self = [super init];
    if (self) {
        _journalURL = [url copy];
        _directory = -1;
        _descriptor = -1;
    }
    return self;
}

- (void)dealloc {
    if (_descriptor >= 0) close(_descriptor);
    if (_directory >= 0) close(_directory);
}

- (int)descriptor { return _descriptor; }
- (NSString *)device { return _record[@"device"] ?: @""; }
- (NSString *)uplink { return _record[@"plan"][@"uplink"] ?: @""; }
- (BOOL)usesIPv6 { return _record[@"plan"][@"defaults"][@"6"] != nil; }

+ (NSArray *)routesFromData:(NSData *)data error:(NSError **)error {
    NSMutableArray *routes = [NSMutableArray array];
    const uint8_t *bytes = data.bytes;
    for (NSUInteger offset = 0; offset < data.length;) {
        struct rt_msghdr header;
        if (data.length - offset < sizeof(header)) goto invalid;
        memcpy(&header, bytes + offset, sizeof(header));
        if (header.rtm_version != RTM_VERSION || header.rtm_type != RTM_GET ||
            header.rtm_msglen < sizeof(header) || header.rtm_msglen > data.length - offset ||
            header.rtm_errno || (header.rtm_addrs & ~((1 << RTAX_MAX) - 1))) goto invalid;
        NSUInteger cursor = offset + sizeof(header), end = offset + header.rtm_msglen;
        const struct sockaddr *slots[RTAX_MAX] = {};
        for (int slot = 0; slot < RTAX_MAX; slot++) {
            if (!(header.rtm_addrs & (1 << slot))) continue;
            if (end - cursor < 2) goto invalid;
            const struct sockaddr *addr = (const struct sockaddr *)(bytes + cursor);
            NSUInteger stride = MAX(4u, (addr->sa_len + 3u) & ~3u);
            if (stride > end - cursor || (addr->sa_len < 2 && slot != RTAX_NETMASK)) goto invalid;
            slots[slot] = addr;
            cursor += stride;
        }
        if (cursor != end || !slots[RTAX_DST]) goto invalid;
        offset = end;
        int family = slots[RTAX_DST]->sa_family;
        if (family != AF_INET && family != AF_INET6) continue;
        NSString *destination = LFAddress(slots[RTAX_DST]), *gateway = LFGateway(slots[RTAX_GATEWAY]);
        int prefix = header.rtm_flags & RTF_HOST ? (family == AF_INET ? 32 : 128) : LFPrefix(slots[RTAX_NETMASK], family);
        if (!destination || !gateway || !header.rtm_index || prefix < 0) goto invalid;
        [routes addObject:@{@"dst": destination, @"gateway": gateway, @"prefix": @(prefix),
                            @"index": @(header.rtm_index), @"flags": @(header.rtm_flags)}];
    }
    return routes;
invalid:
    LFFail(error, LFTunnelErrorConflict, @"Unreadable Darwin routing table");
    return nil;
}

- (NSArray *)routes:(NSError **)error {
    int mib[] = {CTL_NET, PF_ROUTE, 0, 0, NET_RT_DUMP, 0};
    for (int attempt = 0; attempt < 3; attempt++) {
        size_t size = 0;
        if (sysctl(mib, 6, NULL, &size, NULL, 0) < 0) break;
        if (!size || size > 64 * 1024 * 1024) { errno = EOVERFLOW; break; }
        NSMutableData *data = [NSMutableData dataWithLength:size];
        if (sysctl(mib, 6, data.mutableBytes, &size, NULL, 0) == 0) {
            data.length = size;
            return [LFTunnel routesFromData:data error:error];
        }
        if (errno != ENOMEM) break;
    }
    LFSystemError(error, @"Read Darwin routing table", errno);
    return nil;
}

- (NSDictionary *)interfaces:(NSError **)error {
    struct ifaddrs *head = NULL;
    if (getifaddrs(&head) < 0) { LFSystemError(error, @"Read interfaces", errno); return nil; }
    NSMutableDictionary *interfaces = [NSMutableDictionary dictionary];
    BOOL valid = YES;
    for (struct ifaddrs *item = head; item; item = item->ifa_next) {
        const struct sockaddr *addr = item->ifa_addr;
        if (!addr) continue;
        NSString *name = @(item->ifa_name);
        NSMutableDictionary *info = interfaces[name];
        if (!info) interfaces[name] = info = [@{@"addresses": [NSMutableArray array]} mutableCopy];
        if (addr->sa_family == AF_LINK) {
            info[@"index"] = @(((const struct sockaddr_dl *)addr)->sdl_index);
            info[@"flags"] = @(item->ifa_flags);
            if (item->ifa_data) info[@"mtu"] = @(((struct if_data *)item->ifa_data)->ifi_mtu);
        } else if (addr->sa_family == AF_INET || addr->sa_family == AF_INET6) {
            NSString *ip = LFAddress(addr);
            int prefix = LFPrefix(item->ifa_netmask, addr->sa_family);
            if (!ip || prefix < 0) { valid = NO; break; }
            NSMutableDictionary *address = [@{@"ip": ip, @"prefix": @(prefix)} mutableCopy];
            if (item->ifa_flags & IFF_POINTOPOINT) address[@"peer"] = LFAddress(item->ifa_dstaddr);
            [info[@"addresses"] addObject:address];
        }
    }
    freeifaddrs(head);
    for (NSDictionary *link in interfaces.allValues) if (![link[@"index"] unsignedIntValue]) valid = NO;
    if (!valid) { LFFail(error, LFTunnelErrorConflict, @"Incomplete interface snapshot"); return nil; }
    return interfaces;
}

- (int)lookup:(NSString *)address scope:(unsigned)scope error:(NSError **)error {
    return LFRouteRequest(address, scope, NO, error);
}

- (BOOL)addSplit:(NSString *)destination error:(NSError **)error {
    return LFRouteRequest(destination, [_record[@"index"] unsignedIntValue], YES, error) >= 0;
}

+ (NSArray *)resolversFromText:(NSString *)text error:(NSError **)error {
    NSMutableArray *resolvers = [NSMutableArray array];
    NSMutableDictionary *resolver = nil;
    NSString *section = nil;
    NSCharacterSet *space = NSCharacterSet.whitespaceAndNewlineCharacterSet;
    for (NSString *raw in [text componentsSeparatedByCharactersInSet:NSCharacterSet.newlineCharacterSet]) {
        NSString *line = [raw stringByTrimmingCharactersInSet:space];
        if (!line.length) continue;
        if ([@[@"DNS configuration", @"DNS configuration (for scoped queries)",
               @"DNS configuration (for service-specific queries)"] containsObject:line]) {
            section = line;
            resolver = nil;
            continue;
        }
        if ([line hasPrefix:@"resolver #"] && section) {
            resolver = [@{@"section": section, @"servers": [NSMutableArray array]} mutableCopy];
            [resolvers addObject:resolver];
            continue;
        }
        NSRange separator = [line rangeOfString:@":"];
        if (!resolver || separator.location == NSNotFound) goto invalid;
        NSString *key = [[line substringToIndex:separator.location] stringByTrimmingCharactersInSet:space];
        NSString *value = [[line substringFromIndex:NSMaxRange(separator)] stringByTrimmingCharactersInSet:space];
        if ([key hasPrefix:@"nameserver["]) {
            [resolver[@"servers"] addObject:value];
        } else if ([key hasPrefix:@"search domain["] || [@[@"domain", @"port", @"options", @"timeout", @"order",
                   @"if_index", @"flags", @"reach"] containsObject:key]) {
            if (resolver[key]) goto invalid;
            resolver[key] = value;
        } else goto invalid;
    }
    if (resolvers.count) return resolvers;
invalid:
    LFFail(error, LFTunnelErrorConflict, @"Effective resolver configuration is unavailable or unsupported");
    return nil;
}

- (NSDictionary *)networkState:(NSError **)error {
    SCDynamicStoreRef store = SCDynamicStoreCreate(NULL, CFSTR("LFTunnel"), NULL, NULL);
    NSArray *keys = @[@"State:/Network/Global/IPv4", @"State:/Network/Global/IPv6"];
    NSDictionary *global = store ? CFBridgingRelease(SCDynamicStoreCopyMultiple(store, (__bridge CFArrayRef)keys, NULL)) : nil;
    if (store) CFRelease(store);
    NSArray *interfaces = CFBridgingRelease(SCNetworkInterfaceCopyAll());
    if (!global || !interfaces) {
        LFFail(error, LFTunnelErrorConflict, @"SystemConfiguration could not identify the primary physical interface");
        return nil;
    }
    NSMutableArray *physical = [NSMutableArray array];
    for (id item in interfaces) {
        SCNetworkInterfaceRef interface = (__bridge SCNetworkInterfaceRef)item;
        NSString *type = (__bridge NSString *)SCNetworkInterfaceGetInterfaceType(interface);
        NSString *name = (__bridge NSString *)SCNetworkInterfaceGetBSDName(interface);
        if ([name hasPrefix:@"en"] && ([type isEqual:(__bridge NSString *)kSCNetworkInterfaceTypeEthernet] ||
                                      [type isEqual:(__bridge NSString *)kSCNetworkInterfaceTypeIEEE80211])) {
            [physical addObject:name];
        }
    }
    NSMutableDictionary *primary = [NSMutableDictionary dictionary];
    primary[@"4"] = global[keys[0]][(__bridge NSString *)kSCDynamicStorePropNetPrimaryInterface];
    primary[@"6"] = global[keys[1]][(__bridge NSString *)kSCDynamicStorePropNetPrimaryInterface];
    NSTask *task = [NSTask new];
    task.executableURL = [NSURL fileURLWithPath:@"/usr/sbin/scutil"];
    task.arguments = @[@"--dns"];
    task.environment = @{@"LC_ALL": @"C"};
    NSPipe *pipe = [NSPipe pipe];
    task.standardInput = NSFileHandle.fileHandleWithNullDevice;
    task.standardOutput = pipe;
    task.standardError = NSFileHandle.fileHandleWithNullDevice;
    if (![task launchAndReturnError:error]) return nil;
    NSData *output = [pipe.fileHandleForReading readDataToEndOfFile];
    [task waitUntilExit];
    NSString *text = [[NSString alloc] initWithData:output encoding:NSUTF8StringEncoding];
    NSArray *resolvers = [LFTunnel resolversFromText:task.terminationStatus == 0 ? text : @"" error:error];
    return resolvers ? @{@"primary": primary, @"physical": physical, @"resolvers": resolvers} : nil;
}

static BOOL LFSpecificPath(NSArray *routes, NSString *address, unsigned index, BOOL scoped) {
    for (NSDictionary *route in routes) {
        NSUInteger prefix = [route[@"prefix"] unsignedIntegerValue];
        if (prefix <= 1 || [route[@"index"] unsignedIntValue] != index || !LFUsable(route) ||
            (!scoped && LFScoped(route)) || ([route[@"flags"] intValue] & (RTF_WASCLONED | RTF_DYNAMIC))) continue;
        if (LFContains(route[@"dst"], prefix, address)) return YES;
    }
    return NO;
}

- (BOOL)checkResolvers:(NSArray *)resolvers routes:(NSArray *)routes links:(NSDictionary *)links
                 error:(NSError **)error {
    BOOL defaultDNS = NO;
    for (NSDictionary *resolver in resolvers) {
        NSString *section = resolver[@"section"], *options = resolver[@"options"];
        NSArray *servers = resolver[@"servers"];
        if ([options isEqual:@"mdns"] && !servers.count && [resolver[@"domain"] length]) continue;
        if (options.length || !servers.count || [section containsString:@"service-specific"]) {
            return LFFail(error, LFTunnelErrorConflict, @"Cannot verify the upstream path of a system resolver");
        }
        BOOL scoped = [section containsString:@"scoped queries"];
        unsigned scope = 0;
        NSString *binding = resolver[@"if_index"];
        if (binding) {
            for (NSString *name in links) {
                NSNumber *index = links[name][@"index"];
                if ([binding isEqual:[NSString stringWithFormat:@"%@ (%@)", index, name]]) scope = index.unsignedIntValue;
            }
            if (!scope || scope == [_record[@"index"] unsignedIntValue]) {
                return LFFail(error, LFTunnelErrorConflict, @"Resolver interface binding is unavailable");
            }
        }
        if (scoped && !scope) return LFFail(error, LFTunnelErrorConflict, @"Scoped resolver lacks an interface");
        for (NSString *server in servers) {
            NSArray *parts = [server componentsSeparatedByString:@"%"];
            NSString *ip = parts.firstObject;
            BOOL zoned = parts.count == 2 && scope && [links[parts.lastObject][@"index"] unsignedIntValue] == scope;
            if (!LFIP(ip) || (parts.count != 1 && !zoned) || LFContains(@"127.0.0.0", 8, ip) ||
                [ip isEqual:@"::1"] || LFOverlapsPool(ip, LFIP(ip).length * 8)) {
                return LFFail(error, LFTunnelErrorConflict, [@"Unverifiable resolver upstream " stringByAppendingString:server]);
            }
            if (scope && [self lookup:ip scope:scope error:error] != (int)scope) {
                return LFFail(error, LFTunnelErrorConflict, [@"Resolver lost its scoped route to " stringByAppendingString:server]);
            }
            if (!scoped && !zoned) {
                int effective = [self lookup:ip scope:0 error:error];
                if (effective <= 0 || (scope && effective != (int)scope) ||
                    !LFSpecificPath(routes, ip, (unsigned)effective, NO)) {
                    return LFFail(error, LFTunnelErrorConflict, [@"Split routes would intercept DNS to " stringByAppendingString:server]);
                }
            }
        }
        if (!scoped && !resolver[@"domain"]) defaultDNS = YES;
    }
    return defaultDNS || LFFail(error, LFTunnelErrorConflict, @"No verifiable default unicast resolver");
}

static BOOL LFIntrinsicRoute(NSDictionary *route) {
    NSString *ip = route[@"dst"];
    NSUInteger prefix = [route[@"prefix"] unsignedIntegerValue];
    if (prefix == 0) return LFScoped(route) && LFContains(@"fe80::", 10, route[@"gateway"]);
    if (prefix >= 30 && LFContains(LFLocal4, 30, ip)) return YES;
    if (prefix >= 126 && LFContains(LFLocal6, 126, ip)) return YES;
    return (prefix >= 10 && LFContains(@"fe80::", 10, ip)) ||
           (prefix >= 8 && LFContains(@"ff00::", 8, ip)) ||
           (prefix >= 4 && LFContains(@"224.0.0.0", 4, ip)) ||
           (prefix == 32 && [ip isEqual:@"255.255.255.255"]);
}

static NSDictionary *LFRouteIdentity(NSDictionary *route) {
    int flags = [route[@"flags"] intValue] & (RTF_GATEWAY | RTF_HOST | RTF_STATIC | RTF_IFSCOPE |
                                              RTF_REJECT | RTF_BLACKHOLE | RTF_MODIFIED);
    return @{@"dst": route[@"dst"], @"prefix": route[@"prefix"], @"gateway": route[@"gateway"], @"flags": @(flags)};
}

- (BOOL)checkAddresses:(NSDictionary *)links configured:(BOOL)configured error:(NSError **)error {
    for (NSString *name in links) {
        BOOL owned = _descriptor >= 0 && [name isEqual:self.device];
        BOOL v4 = NO, v6 = NO;
        NSDictionary *link = links[name];
        for (NSDictionary *address in link[@"addresses"]) {
            NSString *ip = address[@"ip"];
            NSUInteger prefix = [address[@"prefix"] unsignedIntegerValue];
            if (owned) {
                if ([ip isEqual:LFLocal4] && prefix == 30 && [address[@"peer"] isEqual:@"198.18.0.2"]) v4 = YES;
                else if ([ip isEqual:LFLocal6] && prefix == 126) v6 = YES;
                else if (!LFContains(@"fe80::", 10, ip)) {
                    return LFFail(error, LFTunnelErrorConflict, [@"Unexpected address on " stringByAppendingString:name]);
                }
            } else if (LFOverlapsPool(ip, prefix) ||
                       (address[@"peer"] && LFOverlapsPool(address[@"peer"], LFIP(address[@"peer"]).length * 8))) {
                return LFFail(error, LFTunnelErrorConflict, [NSString stringWithFormat:@"Tunnel address space overlaps %@ on %@", ip, name]);
            }
        }
        if (owned && configured && (!v4 || !v6 || [link[@"mtu"] intValue] != LFMTU ||
            !([link[@"flags"] intValue] & IFF_UP) || !([link[@"flags"] intValue] & IFF_POINTOPOINT))) {
            return LFFail(error, LFTunnelErrorConflict, @"Tunnel address, peer, MTU or interface flags changed");
        }
    }
    return YES;
}

- (BOOL)checkPaths:(NSArray *)splits routes:(NSArray *)routes links:(NSDictionary *)links
            uplink:(unsigned)uplinkIndex active:(BOOL)active error:(NSError **)error {
    NSDictionary *probes = @{@"0.0.0.0": @[@"9.9.9.9", @"64.6.64.6"], @"128.0.0.0": @[@"208.67.222.222", @"149.112.112.112"],
                             @"::": @[@"2001:4860:4860::8888", @"2606:4700:4700::1111"], @"8000::": @[@"a000::1", @"c000::1"]};
    for (NSString *split in splits) {
        BOOL checked = NO;
        for (NSString *ip in probes[split]) {
            BOOL specific = NO;
            for (NSDictionary *route in routes) {
                NSUInteger prefix = [route[@"prefix"] unsignedIntegerValue];
                if (prefix > 1 && !LFScoped(route) && LFContains(route[@"dst"], prefix, ip)) { specific = YES; break; }
            }
            if (specific) continue;
            int expected = active ? [_record[@"index"] intValue] : (int)uplinkIndex;
            checked = [self lookup:ip scope:0 error:error] == expected &&
                      [self lookup:ip scope:uplinkIndex error:error] == (int)uplinkIndex;
            if (!checked) return LFFail(error, LFTunnelErrorConflict, [@"Unexpected effective or bound route to " stringByAppendingString:ip]);
            break;
        }
        if (!checked) return LFFail(error, LFTunnelErrorConflict, [@"Cannot verify effective routes for " stringByAppendingString:split]);
    }
    int loopback = [links[@"lo0"][@"index"] intValue];
    if (!loopback) return LFFail(error, LFTunnelErrorConflict, @"Loopback interface unavailable");
    if ([splits containsObject:@"0.0.0.0"]) {
        BOOL linkLocal = NO, loopNet = NO;
        for (NSDictionary *route in routes) {
            NSUInteger prefix = [route[@"prefix"] unsignedIntegerValue];
            if (prefix <= 1 || LFScoped(route) || !LFUsable(route)) continue;
            if (prefix <= 16 && LFContains(route[@"dst"], prefix, @"169.254.0.0")) linkLocal = YES;
            if (prefix <= 8 && [route[@"index"] intValue] == loopback && LFContains(route[@"dst"], prefix, @"127.0.0.0")) loopNet = YES;
        }
        if (!linkLocal || !loopNet || [self lookup:@"127.0.0.1" scope:0 error:error] != loopback) {
            return LFFail(error, LFTunnelErrorConflict, @"IPv4 loopback or link-local route would be intercepted");
        }
    }
    if ([splits containsObject:@"::"] && ([self lookup:@"::1" scope:0 error:error] != loopback ||
        [self lookup:@"fe80::1" scope:uplinkIndex error:error] != (int)uplinkIndex)) {
        return LFFail(error, LFTunnelErrorConflict, @"IPv6 loopback or scoped link-local route is unavailable");
    }
    return YES;
}

- (NSDictionary *)planWithLinks:(NSDictionary *)links routes:(NSArray *)routes
                          active:(BOOL)active error:(NSError **)error {
    NSDictionary *state = [self networkState:error];
    if (!state || ![self checkAddresses:links configured:_descriptor >= 0 error:error]) return nil;
    NSMutableDictionary *defaults = [NSMutableDictionary dictionary];
    NSMutableSet *observed = [NSMutableSet set];
    NSString *uplink = nil;
    NSNumber *ownedIndex = _record[@"index"];
    for (NSDictionary *route in routes) {
        NSString *ip = route[@"dst"];
        BOOL v4 = LFIP(ip).length == 4;
        NSString *family = v4 ? @"4" : @"6";
        NSUInteger prefix = [route[@"prefix"] unsignedIntegerValue];
        NSNumber *index = route[@"index"];
        if (prefix == 0 && !LFScoped(route)) {
            NSString *name = state[@"primary"][family];
            NSDictionary *link = name ? links[name] : nil;
            int flags = [link[@"flags"] intValue];
            BOOL hasAddress = NO;
            for (NSDictionary *address in link[@"addresses"]) {
                NSString *local = address[@"ip"];
                if ((LFIP(local).length == 4) == v4 && !LFContains(@"fe80::", 10, local) &&
                    !LFContains(@"169.254.0.0", 16, local)) hasAddress = YES;
            }
            if (!hasAddress || !LFUsable(route) || defaults[family] || ![link[@"index"] isEqual:index] ||
                ![state[@"physical"] containsObject:name] || (uplink && ![name isEqual:uplink]) ||
                (flags & (IFF_UP | IFF_RUNNING | IFF_LOOPBACK | IFF_POINTOPOINT)) != (IFF_UP | IFF_RUNNING)) {
                LFFail(error, LFTunnelErrorConflict, [NSString stringWithFormat:@"Ambiguous or nonphysical IPv%@ default route", family]);
                return nil;
            }
            defaults[family] = route[@"gateway"];
            uplink = name;
        } else if (prefix == 1) {
            if (!active || !LFOwnSplit(route, ownedIndex) || ![_record[@"added"] containsObject:ip] || [observed containsObject:ip]) {
                LFFail(error, LFTunnelErrorConflict, [NSString stringWithFormat:@"Competing split route %@/1 on interface %@", ip, index]);
                return nil;
            }
            [observed addObject:ip];
        } else if (prefix > 1) {
            BOOL localHost = _descriptor >= 0 && [index isEqual:links[@"lo0"][@"index"]] &&
                             prefix == (v4 ? 32u : 128u) && ([ip isEqual:LFLocal4] || [ip isEqual:LFLocal6]);
            if (![index isEqual:ownedIndex] && !localHost && LFOverlapsPool(ip, prefix)) {
                LFFail(error, LFTunnelErrorConflict, [NSString stringWithFormat:@"Tunnel address space overlaps route %@/%lu", ip, (unsigned long)prefix]);
                return nil;
            }
            if (!LFScoped(route) && prefix <= 8 && !LFIntrinsicRoute(route) && !LFContains(@"10.0.0.0", 8, ip) &&
                ![index isEqual:links[@"lo0"][@"index"]] && ![index isEqual:links[state[@"primary"][family] ?: @""][@"index"]]) {
                LFFail(error, LFTunnelErrorConflict, [NSString stringWithFormat:@"Competing broad route %@/%lu", ip, (unsigned long)prefix]);
                return nil;
            }
        }
    }
    NSArray *splits = LFSplits(defaults);
    if (!uplink || defaults.count != [state[@"primary"] count] ||
        (active && ![observed isEqual:[NSSet setWithArray:splits]])) {
        LFFail(error, LFTunnelErrorConflict, @"Incomplete default or split-route readback");
        return nil;
    }
    NSNumber *index = links[uplink][@"index"];
    if (![self checkResolvers:state[@"resolvers"] routes:routes links:links error:error] ||
        ![self checkPaths:splits routes:routes links:links uplink:index.unsignedIntValue active:active error:error]) return nil;
    return @{@"uplink": uplink, @"uplinkIndex": index, @"defaults": defaults, @"resolvers": state[@"resolvers"]};
}

- (int)openUnit:(int)unit error:(NSError **)error {
    int sock = LFSocket(PF_SYSTEM, SOCK_DGRAM, SYSPROTO_CONTROL, error);
    if (sock < 0) return -1;
    struct ctl_info control = {};
    strlcpy(control.ctl_name, UTUN_CONTROL_NAME, sizeof(control.ctl_name));
    int result = ioctl(sock, CTLIOCGINFO, &control);
    if (result == 0) {
        struct sockaddr_ctl addr = {.sc_len = sizeof(addr), .sc_family = AF_SYSTEM, .ss_sysaddr = AF_SYS_CONTROL,
                                    .sc_id = control.ctl_id, .sc_unit = (uint32_t)unit + 1};
        result = connect(sock, (const struct sockaddr *)&addr, sizeof(addr));
    }
    if (result == 0) return sock;
    int failure = errno;
    close(sock);
    LFSystemError(error, @"Acquire session utun", failure);
    return -1;
}

- (BOOL)ownsDevice:(NSError **)error {
    char name[IFNAMSIZ] = {};
    socklen_t size = sizeof(name);
    if (_descriptor >= 0 && getsockopt(_descriptor, SYSPROTO_CONTROL, UTUN_OPT_IFNAME, name, &size) == 0 &&
        size && size <= sizeof(name) && memchr(name, '\0', sizeof(name)) && [self.device isEqual:@(name)] &&
        if_nametoindex(name) == [_record[@"index"] unsignedIntValue] && [_record[@"index"] unsignedIntValue]) return YES;
    return LFRecovery(error, @"Cannot prove utun ownership from the helper's original FD", nil);
}

- (BOOL)configureDevice:(NSError **)error {
    if (![self ownsDevice:error]) return NO;
    int sock = LFSocket(AF_INET, SOCK_DGRAM, 0, error);
    if (sock < 0) return NO;
    struct ifreq request = {};
    strlcpy(request.ifr_name, self.device.UTF8String, sizeof(request.ifr_name));
    request.ifr_mtu = LFMTU;
    int result = ioctl(sock, SIOCSIFMTU, &request);
    struct ifaliasreq alias = {};
    strlcpy(alias.ifra_name, request.ifr_name, sizeof(alias.ifra_name));
    struct sockaddr_in ip = LFInet4(LFLocal4), peer = LFInet4(@"198.18.0.2"), mask = LFInet4(@"255.255.255.252");
    memcpy(&alias.ifra_addr, &ip, sizeof(ip));
    memcpy(&alias.ifra_broadaddr, &peer, sizeof(peer));
    memcpy(&alias.ifra_mask, &mask, sizeof(mask));
    if (result == 0) result = ioctl(sock, SIOCAIFADDR, &alias);
    if (result == 0) result = ioctl(sock, SIOCGIFFLAGS, &request);
    if (result == 0) {
        request.ifr_flags |= IFF_UP;
        result = ioctl(sock, SIOCSIFFLAGS, &request);
    }
    int failure = errno;
    close(sock);
    if (result < 0) return LFSystemError(error, @"Configure tunnel MTU, IPv4 and flags", failure);
    sock = LFSocket(AF_INET6, SOCK_DGRAM, 0, error);
    if (sock < 0) return NO;
    struct in6_aliasreq alias6 = {};
    strlcpy(alias6.ifra_name, request.ifr_name, sizeof(alias6.ifra_name));
    alias6.ifra_addr = LFInet6(LFLocal6);
    alias6.ifra_prefixmask = LFInet6(@"ffff:ffff:ffff:ffff:ffff:ffff:ffff:fffc");
    alias6.ifra_lifetime.ia6t_vltime = UINT32_MAX;
    alias6.ifra_lifetime.ia6t_pltime = UINT32_MAX;
    result = ioctl(sock, SIOCAIFADDR_IN6, &alias6);
    failure = errno;
    close(sock);
    return result == 0 || LFSystemError(error, @"Configure tunnel IPv6", failure);
}

- (BOOL)detachFamily:(int)family addresses:(NSArray *)addresses error:(NSError **)error {
    if (![self ownsDevice:error]) return NO;
    int sock = LFSocket(family, SOCK_DGRAM, 0, error);
    if (sock < 0) return NO;
    struct ifreq interface = {};
    strlcpy(interface.ifr_name, self.device.UTF8String, sizeof(interface.ifr_name));
    int failure = 0;
    for (NSDictionary *address in addresses) {
        NSString *ip = address[@"ip"];
        int result;
        if (family == AF_INET && LFIP(ip).length == 4) {
            struct sockaddr_in local = LFInet4(ip);
            memcpy(&interface.ifr_addr, &local, sizeof(local));
            result = ioctl(sock, SIOCDIFADDR, &interface);
        } else if (family == AF_INET6 && LFIP(ip).length == 16) {
            struct in6_ifreq local = {};
            strlcpy(local.ifr_name, interface.ifr_name, sizeof(local.ifr_name));
            local.ifr_addr = LFInet6(ip);
            if (LFContains(@"fe80::", 10, ip)) local.ifr_addr.sin6_scope_id = [_record[@"index"] unsignedIntValue];
            result = ioctl(sock, SIOCDIFADDR_IN6, &local);
        } else continue;
        if (result < 0 && errno != EADDRNOTAVAIL) { failure = errno; break; }
    }
    // Darwin SIOCPROTODETACH removes routes by interface and family. RTM_DELETE
    // selects an unscoped prefix and could delete a concurrently replaced route.
    if (!failure && ioctl(sock, _IOWR('i', 81, struct ifreq), &interface) < 0 &&
        errno != ENXIO && errno != ENOENT) failure = errno;
    close(sock);
    return !failure || LFSystemError(error, @"Withdraw tunnel protocol and its routes", failure);
}

- (void)closeOriginal {
    close(_descriptor);
    _descriptor = -1;
}
