#ifndef NET_CORE_H
#define NET_CORE_H

#include <3ds.h>

#define MAX_SERVER_PROFILES    8
#define MAX_DISCOVERED_SERVERS 8
#define SYSMON_DISCOVER_PORT   7339

#define SYSMON_VERSION      "1.0.0"
#define SYSMON_CFG_DIR      "sdmc:/config/sysmon"
#define SYSMON_CFG_PATH     "sdmc:/config/sysmon/sysmon_cfg.txt"
#define SYSMON_CFG_LEGACY   "sdmc:/sysmon_cfg.txt"
#define SYSMON_POMO_PATH    "sdmc:/config/sysmon/sysmon_pomo.txt"
#define SYSMON_POMO_LEGACY  "sdmc:/sysmon_pomo.txt"
#define SYSMON_THEME_PATH   "sdmc:/config/sysmon/sysmon_theme.txt"
#define SYSMON_THEME_LEGACY "sdmc:/sysmon_theme.txt"
#define SYSMON_DESK_PATH    "sdmc:/config/sysmon/sysmon_desk.txt"

typedef struct
{
    char name[16];
    char ip[60];
    int  port;
    char pin[16];
} ServerProfile;

typedef struct
{
    char name[16];
    char ip[60];
    int  port;
    char ver[16];
} DiscoveredServer;

extern ServerProfile g_profiles[MAX_SERVER_PROFILES];
extern int g_profile_count;
extern int g_profile_index;
extern char g_auth_key[16];
extern char g_srv_ip[64];
extern int g_srv_port;

void   sysmon_ensure_config_dir(void);
Result net_core_init(const char *ip, int port);
void   net_core_exit(void);
void   net_core_set_target(const char *ip, int port, const char *pin);
void   network_load_profiles(void);
void   network_save_profiles(void);
int    net_discover_servers(DiscoveredServer *out, int max_out, int timeout_ms);

#endif
