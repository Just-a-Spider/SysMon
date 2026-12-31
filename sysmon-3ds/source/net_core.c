#include "net_core.h"
#include <stdlib.h>
#include <string.h>
#include <stdio.h>
#include <malloc.h>
#include <unistd.h>
#include <fcntl.h>
#include <errno.h>
#include <sys/stat.h>
#include <sys/socket.h>
#include <sys/select.h>
#include <netinet/in.h>
#include <arpa/inet.h>
#include <3ds/services/soc.h>
#include <3ds/os.h>
#include <3ds/svc.h>

void sysmon_ensure_config_dir(void)
{
    mkdir("sdmc:/config", 0777);
    mkdir(SYSMON_CFG_DIR, 0777);
}

ServerProfile g_profiles[MAX_SERVER_PROFILES];
int g_profile_count = 0;
int g_profile_index = 0;
char g_auth_key[16] = "1234";
char g_srv_ip[64] = "192.168.0.1";
int g_srv_port = 7341;

static u32 *soc_buffer = NULL;

Result net_core_init(const char *ip, int port)
{
    if (!soc_buffer)
    {
        soc_buffer = (u32 *)memalign(0x1000, 0x20000);
        if (!soc_buffer)
            return -1;
        Result ret = socInit(soc_buffer, 0x20000);
        if (R_FAILED(ret))
        {
            free(soc_buffer);
            soc_buffer = NULL;
            return ret;
        }
    }

    if (ip && ip[0])
        strncpy(g_srv_ip, ip, sizeof(g_srv_ip) - 1);
    g_srv_port = port;

    return 0;
}

void net_core_exit(void)
{
    if (soc_buffer)
    {
        socExit();
        free(soc_buffer);
        soc_buffer = NULL;
    }
}

void net_core_set_target(const char *ip, int port, const char *pin)
{
    if (ip && ip[0])
        strncpy(g_srv_ip, ip, sizeof(g_srv_ip) - 1);
    if (port > 0)
        g_srv_port = port;
    if (pin && pin[0])
    {
        strncpy(g_auth_key, pin, sizeof(g_auth_key) - 1);
        g_auth_key[sizeof(g_auth_key) - 1] = '\0';
    }
}

static int save_profiles_internal(void)
{
    sysmon_ensure_config_dir();
    FILE *f = fopen(SYSMON_CFG_PATH, "w");
    if (!f) return 0;
    fprintf(f, "# %d %d\n", g_profile_index, g_profile_count);
    for (int i = 0; i < g_profile_count; i++)
    {
        fprintf(f, "%s %s %d %s\n",
                g_profiles[i].name,
                g_profiles[i].ip,
                g_profiles[i].port,
                g_profiles[i].pin);
    }
    return fclose(f) == 0;
}

void network_load_profiles(void)
{
    int from_legacy = 0;
    FILE *f = fopen(SYSMON_CFG_PATH, "r");
    if (!f)
    {
        f = fopen(SYSMON_CFG_LEGACY, "r");
        if (f) from_legacy = 1;
    }
    if (!f)
    {
        // First run: leave empty so initial setup (LAN scan / manual entry) triggers
        g_profile_count = 0;
        g_profile_index = 0;
        g_profiles[0].ip[0] = '\0';
        return;
    }

    // Peek first token to distinguish old format (bare IP) from new ("# active")
    char line[128];
    if (!fgets(line, sizeof(line), f))
    {
        fclose(f);
        g_profile_count = 0;
        g_profile_index = 0;
        g_profiles[0].ip[0] = '\0';
        return;
    }

    // Old format: first line is an IP address (no '#')
    if (line[0] != '#')
    {
        char ip[60] = "192.168.0.1";
        int  port   = 7341;
        char pin[16] = "1234";
        if (sscanf(line, "%59s %d %15s", ip, &port, pin) < 1 || ip[0] == '\0')
        {
            fclose(f);
            g_profile_count = 0;
            g_profile_index = 0;
            g_profiles[0].ip[0] = '\0';
            return;
        }
        g_profile_count = 1;
        snprintf(g_profiles[0].name, sizeof(g_profiles[0].name), "HOME");
        snprintf(g_profiles[0].ip,  sizeof(g_profiles[0].ip),  "%s", ip);
        g_profiles[0].port = port;
        snprintf(g_profiles[0].pin, sizeof(g_profiles[0].pin), "%s", pin);
        g_profile_index = 0;
        snprintf(g_auth_key, sizeof(g_auth_key), "%s", pin);
        fclose(f);
        // Migrate immediately into consolidated config directory
        if (save_profiles_internal() && from_legacy)
            remove(SYSMON_CFG_LEGACY);
        return;
    }

    // New format: first line is "# active_index  num_profiles"
    int active = 0, count = 0;
    sscanf(line + 1, "%d %d", &active, &count);
    if (count < 1 || count > MAX_SERVER_PROFILES)
        count = 1;

    g_profile_count = 0;
    while (g_profile_count < count && fgets(line, sizeof(line), f))
    {
        if (line[0] == '#') continue;
        ServerProfile *p = &g_profiles[g_profile_count];
        char name[16], ip[60], pin[16];
        int  port = 7341;
        if (sscanf(line, "%15s %59s %d %15s", name, ip, &port, pin) >= 3)
        {
            snprintf(p->name, sizeof(p->name), "%s", name);
            snprintf(p->ip,   sizeof(p->ip),   "%s", ip);
            p->port = port;
            snprintf(p->pin,  sizeof(p->pin),  "%s", pin);
            g_profile_count++;
        }
    }
    fclose(f);

    if (g_profile_count == 0)
    {
        g_profile_index = 0;
        g_profiles[0].ip[0] = '\0';
        return;
    }

    g_profile_index = (active >= 0 && active < g_profile_count) ? active : 0;
    strncpy(g_auth_key, g_profiles[g_profile_index].pin, sizeof(g_auth_key) - 1);
    g_auth_key[sizeof(g_auth_key) - 1] = '\0';

    if (from_legacy && save_profiles_internal())
        remove(SYSMON_CFG_LEGACY);
}

void network_save_profiles(void)
{
    save_profiles_internal();
}

static int parse_json_str_field(const char *json, const char *key, char *out, int out_size)
{
    char pattern[32];
    snprintf(pattern, sizeof(pattern), "\"%s\":\"", key);
    const char *p = strstr(json, pattern);
    if (!p) return 0;
    p += strlen(pattern);
    int i = 0;
    while (*p && *p != '"' && i < out_size - 1)
        out[i++] = *p++;
    out[i] = '\0';
    return i > 0;
}

int net_discover_servers(DiscoveredServer *out, int max_out, int timeout_ms)
{
    if (!out || max_out <= 0) return 0;
    if (timeout_ms <= 0) timeout_ms = 1500;

    if (!soc_buffer)
    {
        if (R_FAILED(net_core_init(NULL, g_srv_port)))
            return 0;
    }

    int sock = socket(AF_INET, SOCK_DGRAM, IPPROTO_UDP);
    if (sock < 0) return 0;

    int bcast = 1;
    setsockopt(sock, SOL_SOCKET, SO_BROADCAST, &bcast, sizeof(bcast));
    int flags = fcntl(sock, F_GETFL, 0);
    fcntl(sock, F_SETFL, flags | O_NONBLOCK);

    struct sockaddr_in local_addr;
    memset(&local_addr, 0, sizeof(local_addr));
    local_addr.sin_family = AF_INET;
    local_addr.sin_addr.s_addr = htonl(INADDR_ANY);
    local_addr.sin_port = 0;
    bind(sock, (struct sockaddr *)&local_addr, sizeof(local_addr));

    struct sockaddr_in bcast_addr;
    memset(&bcast_addr, 0, sizeof(bcast_addr));
    bcast_addr.sin_family = AF_INET;
    bcast_addr.sin_port = htons(SYSMON_DISCOVER_PORT);
    bcast_addr.sin_addr.s_addr = htonl(INADDR_BROADCAST);

    static const char probe[] = "SYSMON_DISCOVER_V1";
    sendto(sock, probe, sizeof(probe) - 1, 0, (struct sockaddr *)&bcast_addr, sizeof(bcast_addr));

    int found = 0;
    int sent_second = 0;
    u64 start_ms = osGetTime();

    while (found < max_out)
    {
        u64 elapsed = osGetTime() - start_ms;
        if ((int)elapsed >= timeout_ms) break;

        if (!sent_second && elapsed >= 400)
        {
            sendto(sock, probe, sizeof(probe) - 1, 0, (struct sockaddr *)&bcast_addr, sizeof(bcast_addr));
            sent_second = 1;
        }

        fd_set rset;
        FD_ZERO(&rset);
        FD_SET(sock, &rset);
        struct timeval tv;
        tv.tv_sec = 0;
        tv.tv_usec = 50000;

        int sel = select(sock + 1, &rset, NULL, NULL, &tv);
        if (sel > 0 && FD_ISSET(sock, &rset))
        {
            char buf[256];
            struct sockaddr_in from;
            socklen_t from_len = sizeof(from);
            int recvd = recvfrom(sock, buf, sizeof(buf) - 1, 0, (struct sockaddr *)&from, &from_len);
            if (recvd > 0)
            {
                buf[recvd] = '\0';
                if (!strstr(buf, "SYSMON_HERE_V1"))
                    continue;

                char ip[60] = {0};
                if (!inet_ntop(AF_INET, &from.sin_addr, ip, sizeof(ip)))
                    continue;

                int port = 7341;
                const char *port_p = strstr(buf, "\"port\":");
                if (port_p)
                    sscanf(port_p, "\"port\":%d", &port);

                int dup = 0;
                for (int i = 0; i < found; i++)
                {
                    if (strcmp(out[i].ip, ip) == 0 && out[i].port == port)
                    {
                        dup = 1;
                        break;
                    }
                }
                if (dup) continue;

                DiscoveredServer *s = &out[found];
                memset(s, 0, sizeof(*s));
                snprintf(s->ip, sizeof(s->ip), "%s", ip);
                s->port = (port > 0 && port <= 65535) ? port : 7341;
                if (!parse_json_str_field(buf, "name", s->name, sizeof(s->name)))
                    snprintf(s->name, sizeof(s->name), "SYSMON-PC");
                if (!parse_json_str_field(buf, "ver", s->ver, sizeof(s->ver)))
                    snprintf(s->ver, sizeof(s->ver), "?");
                found++;
            }
        }
        else
        {
            svcSleepThread(10 * 1000000LL);
        }
    }

    close(sock);
    return found;
}
