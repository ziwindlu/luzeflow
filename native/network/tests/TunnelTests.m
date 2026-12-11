#import "../Tunnel.h"
#include <stdio.h>
#include <stdlib.h>

@interface LFTunnel (ParserTests)
+ (NSArray *)resolversFromText:(NSString *)text error:(NSError **)error;
+ (NSArray *)routesFromData:(NSData *)data error:(NSError **)error;
@end

#define CHECK(...) do { if (!(__VA_ARGS__)) { \
    fprintf(stderr, "%s:%d: %s\n", __FILE__, __LINE__, #__VA_ARGS__); abort(); \
} } while (0)

int main(void) {
    @autoreleasepool {
        NSString *dns = @"DNS configuration\nresolver #1\n  nameserver[0] : 192.0.2.53\n"
                         "DNS configuration (for scoped queries)\nresolver #1\n"
                         "  nameserver[0] : fe80::1%en7\n  if_index : 7 (en7)\n";
        NSError *error = nil;
        NSArray *resolvers = [LFTunnel resolversFromText:dns error:&error];
        CHECK(!error && resolvers.count == 2);
        CHECK([resolvers[0][@"servers"] isEqual:@[@"192.0.2.53"]]);
        CHECK([resolvers[1][@"servers"] isEqual:@[@"fe80::1%en7"]]);
        CHECK([resolvers[1][@"section"] isEqual:@"DNS configuration (for scoped queries)"]);
        CHECK([resolvers[1][@"if_index"] isEqual:@"7 (en7)"]);
        puts("PASS separate default and scoped resolver snapshots");

        CHECK(![LFTunnel resolversFromText:[dns stringByAppendingString:@"  if_index : 8 (en8)\n"]
                                     error:&error]);
        CHECK([error.domain isEqual:LFTunnelErrorDomain] && error.code == LFTunnelErrorConflict);
        puts("PASS reject ambiguous resolver scope");

        error = nil;
        NSData *truncated = [NSData dataWithBytes:"x" length:1];
        CHECK(![LFTunnel routesFromData:truncated error:&error]);
        CHECK([error.domain isEqual:LFTunnelErrorDomain] && error.code == LFTunnelErrorConflict);
        puts("PASS reject truncated routing table");
    }
    return 0;
}
