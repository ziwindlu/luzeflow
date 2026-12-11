#ifndef LUZEFLOW_NETWORK_CLIENT_H
#define LUZEFLOW_NETWORK_CLIENT_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

void *lf_net_connect(void);
void lf_net_close(void *client);
int lf_net_request(void *client, const char *action, uint16_t port, int *out_fd,
                   char *reply, size_t capacity);

#ifdef __cplusplus
}
#endif

#endif
