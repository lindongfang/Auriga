// 限 Windows Installer 的当前用户安装。所有路径在当前操作内重新推导。
#pragma once
#define WIN32_LEAN_AND_MEAN
#define COBJMACROS
#define _WIN32_MSI 500
#include <windows.h>
#include <msi.h>
#include <msiquery.h>
#include <objbase.h>
#include <strsafe.h>
#include <stdbool.h>
#include <stdint.h>
#include <wchar.h>

enum { AU_PATH = 512, AU_ID = 39, AU_USER = 192, AU_DIGEST = 32, AU_OLD = 1, AU_NEW = 2 };
enum { INSTALL_PAIR = 1, UPGRADE_PAIR, REPAIR_PAIR, REMOVE_PAIR, REMOVE_INNER };
enum { ORIGINAL = 1, WRITTEN, RETIRED, FINAL_STATE, RESTORED };
enum { IN_FLIGHT = 1, READY_FOR_INNER, INNER_JOINED, INNER_LEFT, VERIFIED, COMMITTED, ROLLED_BACK };
enum { ROOT_DIR = 1, OUTER_DIR = 2, INNER_DIR = 4 };
enum { AU_FORMAT = 0x41550101 };
typedef enum {
    CHECK_IDENTITY, CHECK_PATHS, CHECK_RESTART, CHECK_REGISTRATION, CHECK_UNKNOWN,
    CHECK_NODE_BUSY, CHECK_DESKTOP_BUSY
} CheckReason;

typedef struct {
    PCWSTR version, product, nodeComponent, desktopComponent;
} Version;

typedef struct {
    WCHAR local[AU_PATH], menu[AU_PATH], programs[AU_PATH], root[AU_PATH], fence[AU_PATH], sid[AU_USER];
} Locations;

typedef struct {
    DWORD version;
    WCHAR package[AU_ID];
    BYTE digest[2][AU_DIGEST];
} Image;

typedef struct {
    DWORD format, operation, version;
    WCHAR family[AU_ID], product[AU_ID], package[AU_ID], sid[AU_USER];
    WCHAR transaction[AU_ID], parent[AU_ID];
    Image before, after;
} Action;

typedef struct {
    DWORD volume, high, low;
} ObjectId;

typedef struct {
    Action outer;
    WCHAR inner[AU_ID];
    ObjectId rootId, outerId, innerId;
    DWORD phase, remaining, deleting;
} Journal;

// 隔离机上的独立只读观察器按此版的定长登记比对。变动须显式更新格式及解码对照。
_Static_assert(sizeof(Image) == 148 && sizeof(Action) == 1084 && sizeof(Journal) == 1212, "unexpected journal format");

// 由组包工具按该包的编译清单生成，普通包编译时没有试验分支。
#include "config.h"

#define AU_EXPORT __declspec(dllexport) UINT __stdcall
#define SAME(a,b) (CompareStringOrdinal((a), -1, (b), -1, TRUE) == CSTR_EQUAL)
#define COPY(dst,src) SUCCEEDED(StringCchCopyW((dst), ARRAYSIZE(dst), (src)))
#define FORMAT(dst,...) SUCCEEDED(StringCchPrintfW((dst), ARRAYSIZE(dst), __VA_ARGS__))

extern const Version versions[3];
extern const Image compiled;
bool valid_id(PCWSTR text);
bool locations(Locations *paths);
bool version_dir(const Locations *paths, DWORD which, PWSTR result);
bool registered_image(const Locations *paths, DWORD which, Image *image, CheckReason *reason);
bool inspect_layout(const Locations *paths, const Action *action, DWORD stage, bool registrations, CheckReason *reason);
bool layout(const Locations *paths, const Action *action, DWORD stage, bool registrations);
bool same_package(MSIHANDLE session, const Locations *paths);
bool valid_action(const Action *action, const Locations *paths);
bool healthy(MSIHANDLE session);
bool recovery_outer(MSIHANDLE session);
bool no_pending_rename(void);
bool prepare_action(MSIHANDLE session, const Locations *paths, Action *action, CheckReason *reason);
bool read_action(MSIHANDLE session, const Locations *paths, Action *action, bool deferred);
bool write_action(MSIHANDLE session, const Action *action);
bool owns_inner(const Journal *journal, const Action *action);
bool journal_absent(void);
bool load_journal(const Locations *paths, Journal *journal);
bool create_journal(const Journal *journal);
bool update_journal(const Journal *journal);
bool clear_journal(const Journal *journal);
bool validate_markers(const Locations *paths, const Journal *journal);
bool enter_maintenance(const Locations *paths, const Action *action);
bool mark_written(const Locations *paths, const Action *action);
bool mark_retired(const Locations *paths, const Action *action);
bool finalize_markers(MSIHANDLE session, const Locations *paths, const Action *action, DWORD direction, bool release, bool recovery);
bool report(MSIHANDLE session, INSTALLMESSAGE kind, PCWSTR message);
#ifdef AU_SAMPLE
bool trial_pause(MSIHANDLE session, PCWSTR phase);
#endif
