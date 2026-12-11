#import "Client.h"

#import <Foundation/Foundation.h>
#import <dispatch/dispatch.h>
#import <xpc/xpc.h>

#include <errno.h>
#include <fcntl.h>
#include <string.h>
#include <unistd.h>

void *lf_net_connect(void) {
    @autoreleasepool {
        xpc_connection_t connection = xpc_connection_create_mach_service(
            "dev.luzeflow.network", NULL, XPC_CONNECTION_MACH_SERVICE_PRIVILEGED);
        if (!connection) return NULL;

        __weak xpc_connection_t weakConnection = connection;
        xpc_connection_set_event_handler(connection, ^(xpc_object_t event) {
            xpc_connection_t current = weakConnection;
            if (current && xpc_get_type(event) == XPC_TYPE_ERROR) {
                xpc_connection_cancel(current);
            }
        });
        xpc_connection_activate(connection);
        return (__bridge_retained void *)connection;
    }
}

void lf_net_close(void *client) {
    if (!client) return;
    @autoreleasepool {
        xpc_connection_t connection = (__bridge_transfer xpc_connection_t)client;
        xpc_connection_cancel(connection);
    }
}

static int LFCopyReply(xpc_object_t response, BOOL prepare, int *outFD,
                       char *reply, size_t capacity) {
    if (response == XPC_ERROR_CONNECTION_INTERRUPTED) return ECONNRESET;
    if (response == XPC_ERROR_CONNECTION_INVALID) return ENOTCONN;
    if (xpc_get_type(response) != XPC_TYPE_DICTIONARY) return EPROTO;

    size_t length = 0;
    const void *bytes = xpc_dictionary_get_data(response, "json", &length);
    if (!bytes || !length || memchr(bytes, '\0', length)) return EPROTO;
    if (length >= capacity || length > 65536) return EMSGSIZE;

    NSData *data = [NSData dataWithBytes:bytes length:length];
    NSDictionary *result = [NSJSONSerialization JSONObjectWithData:data options:0 error:NULL];
    if (![result isKindOfClass:NSDictionary.class]) return EPROTO;
    id success = result[@"success"];
    if (success != (__bridge id)kCFBooleanTrue && success != (__bridge id)kCFBooleanFalse) {
        return EPROTO;
    }

    xpc_object_t attachment = xpc_dictionary_get_value(response, "fd");
    if (prepare && [success boolValue]) {
        if (!attachment || xpc_get_type(attachment) != XPC_TYPE_FD) return EPROTO;
        int descriptor = xpc_fd_dup(attachment);
        if (descriptor < 0) return errno ?: EIO;
        if (fcntl(descriptor, F_SETFD, FD_CLOEXEC) < 0) {
            int error = errno;
            close(descriptor);
            return error;
        }
        *outFD = descriptor;
    } else if (attachment) {
        return EPROTO;
    }
    memcpy(reply, bytes, length);
    reply[length] = '\0';
    return 0;
}

static int LFRequest(xpc_connection_t connection, const char *action, uint16_t port,
                     int *outFD, char *reply, size_t capacity, dispatch_time_t deadline) {
    if (outFD) *outFD = -1;
    if (reply && capacity) reply[0] = '\0';
    if (!connection || !action || !reply || !capacity || strnlen(action, 32) == 32) {
        return EINVAL;
    }
    BOOL prepare = strcmp(action, "prepareTun") == 0;
    if (prepare && !outFD) return EINVAL;

    xpc_object_t request = xpc_dictionary_create(NULL, NULL, 0);
    xpc_dictionary_set_string(request, "action", action);
    if (strcmp(action, "enableProxy") == 0) {
        xpc_dictionary_set_uint64(request, "port", port);
    }
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    __block xpc_object_t response = nil;
    xpc_connection_send_message_with_reply(connection, request, NULL, ^(xpc_object_t event) {
        response = event;
        dispatch_semaphore_signal(done);
    });
    if (dispatch_semaphore_wait(done, deadline) != 0) {
        xpc_connection_cancel(connection);
        return ETIMEDOUT;
    }
    int error = LFCopyReply(response, prepare, outFD, reply, capacity);
    if (error) xpc_connection_cancel(connection);
    return error;
}

int lf_net_request(void *client, const char *action, uint16_t port, int *out_fd,
                   char *reply, size_t capacity) {
    @autoreleasepool {
        return LFRequest((__bridge xpc_connection_t)client, action, port, out_fd, reply, capacity,
                         dispatch_time(DISPATCH_TIME_NOW, 10 * NSEC_PER_SEC));
    }
}
