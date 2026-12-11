#import <Foundation/Foundation.h>

NS_ASSUME_NONNULL_BEGIN

FOUNDATION_EXPORT NSErrorDomain const LFTunnelErrorDomain;
typedef NS_ERROR_ENUM(LFTunnelErrorDomain, LFTunnelError) {
    LFTunnelErrorConflict = 1,
    LFTunnelErrorSystem,
    LFTunnelErrorSequence,
    LFTunnelErrorRecoveryRequired,
};

@interface LFTunnel : NSObject

/// The authenticated helper supplies a fixed URL in its own protected directory.
/// Serialize this object's lifetime and FD handoffs on the helper's session queue.
- (instancetype)initWithJournalURL:(NSURL *)url NS_DESIGNATED_INITIALIZER;
- (instancetype)init NS_UNAVAILABLE;

/// Borrowed, close-on-exec helper original. Pass a duplicate to the ordinary child.
@property (nonatomic, readonly) int descriptor;
@property (nonatomic, readonly, copy) NSString *device;
@property (nonatomic, readonly, copy) NSString *uplink;
@property (nonatomic, readonly) BOOL usesIPv6;

/// Acquires and configures a fresh utun. The default traffic path stays on the uplink.
- (BOOL)prepare:(NSError **)error;
/// Caller has verified child readiness, external FD adoption, binding to uplink
/// (including DNS/outbound dials), and disabled kernel auto-route and DNS edits.
- (BOOL)activate:(NSError **)error;
/// Check on status reads and route, interface or resolver changes. A failed active
/// readback initiates withdrawal. The caller then completes the ordinary stop sequence.
/// Returns NO without an error for a clean off, prepared or withdrawn session.
- (BOOL)isApplied:(NSError **)error;
/// Terminal for this activation. Verifies redirection is gone while retaining the
/// helper FD, so the caller can now stop the child and release all handed-off copies.
- (BOOL)withdraw:(NSError **)error;
/// Withdraws first, then closes the original and verifies device and route removal.
/// A surviving copy, ambiguous ownership or failed readback retains the journal.
/// Release remaining copies and retry until this returns YES before reporting off.
- (BOOL)restore:(NSError **)error;
- (BOOL)hasJournal;

@end

NS_ASSUME_NONNULL_END
