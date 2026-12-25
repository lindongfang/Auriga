// 即时操作核实安装会话。延迟操作只接收会话产生的定长标识和摘要，不接收路径。
#include "guard.h"
#include <sddl.h>

static bool get(MSIHANDLE session, PCWSTR key, PWSTR value, DWORD size) {
    return MsiGetPropertyW(session, key, value, &size) == ERROR_SUCCESS;
}

static bool matches(MSIHANDLE session, PCWSTR name, PCWSTR expected) {
    WCHAR raw[AU_PATH] = {0};
    return get(session, name, raw, ARRAYSIZE(raw)) && !wcscmp(raw, expected);
}

bool recovery_outer(MSIHANDLE session) {
    return matches(session,L"ParentProductCode",L"") && matches(session,L"UPGRADINGPRODUCTCODE",L"");
}

static bool summary_code(MSIHANDLE session) {
    MSIHANDLE database = MsiGetActiveDatabase(session), summary = 0;
    if (!database) return false;
    UINT type = 0;
    WCHAR revision[AU_ID] = {0};
    DWORD length = ARRAYSIZE(revision);
    bool ok = MsiGetSummaryInformationW(database, NULL, 0, &summary) == ERROR_SUCCESS &&
        MsiSummaryInfoGetPropertyW(summary, 9, &type, NULL, NULL, revision, &length) == ERROR_SUCCESS &&
        type == VT_LPSTR && wcscmp(revision, compiled.package) == 0;
    if (summary) MsiCloseHandle(summary);
    MsiCloseHandle(database);
    return ok;
}

bool same_package(MSIHANDLE session, const Locations *p) {
    const Version *own = &versions[AU_VERSION];
    return !MsiGetMode(session, MSIRUNMODE_ADMIN) && !MsiGetMode(session, MSIRUNMODE_ADVERTISE) &&
        matches(session, L"ALLUSERS", L"") && matches(session, L"ProductCode", own->product) &&
        matches(session, L"ProductVersion", own->version) && matches(session, L"UpgradeCode", AU_FAMILY) &&
        matches(session, L"UserSID", p->sid) && summary_code(session);
}

// 不取待操作的路径或正文。存在待处理文件时由系统完成维护后再试。
bool no_pending_rename(void) {
    PCWSTR names[2] = { L"PendingFileRenameOperations", L"PendingFileRenameOperations2" };
    for (DWORD i = 0; i < ARRAYSIZE(names); ++i) {
        DWORD count = 0;
        LSTATUS status = RegGetValueW(HKEY_LOCAL_MACHINE,
            L"SYSTEM\\CurrentControlSet\\Control\\Session Manager", names[i],
            RRF_RT_REG_MULTI_SZ | RRF_SUBKEY_WOW6464KEY, NULL, NULL, &count);
        if (status != ERROR_FILE_NOT_FOUND && !(status == ERROR_SUCCESS && count == 0)) return false;
    }
    return true;
}

bool healthy(MSIHANDLE session) {
    return matches(session, L"MSIRESTARTMANAGERCONTROL", L"DisableShutdown") &&
        matches(session, L"DISABLEROLLBACK", L"") && matches(session, L"RollbackDisabled", L"") &&
        matches(session, L"ReplacedInUseFiles", L"") && matches(session, L"MsiSystemRebootPending", L"") &&
        !MsiGetMode(session, MSIRUNMODE_REBOOTATEND) && !MsiGetMode(session, MSIRUNMODE_REBOOTNOW) &&
        no_pending_rename();
}

static bool target(MSIHANDLE session, PCWSTR name, PCWSTR path) {
    WCHAR resolved[AU_PATH] = {0};
    DWORD n = ARRAYSIZE(resolved);
    if (MsiGetTargetPathW(session, name, resolved, &n) != ERROR_SUCCESS || !n) return false;
    if (resolved[n - 1] == L'\\') resolved[n - 1] = 0;
    return SAME(resolved, path);
}

static bool prior_absent(const Image *image) {
    const Image empty = {0};
    return memcmp(image, &empty, sizeof(empty)) == 0;
}

static bool exact(const Image *image) {
    return !memcmp(image, &compiled, sizeof(compiled));
}

bool valid_action(const Action *a, const Locations *p) {
    if (a->format != AU_FORMAT || a->version != AU_VERSION || a->sid[AU_USER-1] ||
        !valid_id(a->product) || !valid_id(a->package) || !valid_id(a->family) || !valid_id(a->transaction) ||
        !SAME(a->product, versions[AU_VERSION].product) || !SAME(a->package, compiled.package) ||
        !SAME(a->family, AU_FAMILY) || wcscmp(a->sid, p->sid) != 0 ||
        (a->operation == REMOVE_INNER ? !valid_id(a->parent) : a->parent[0] != 0)) return false;
    switch (a->operation) {
        case INSTALL_PAIR: return prior_absent(&a->before) && exact(&a->after);
        case REPAIR_PAIR: return exact(&a->before) && exact(&a->after);
        case REMOVE_PAIR: return exact(&a->before) && prior_absent(&a->after);
        case UPGRADE_PAIR: return AU_VERSION == AU_NEW && a->before.version == AU_OLD &&
            valid_id(a->before.package) && exact(&a->after);
        case REMOVE_INNER: return AU_VERSION == AU_OLD && exact(&a->before) &&
            a->after.version == AU_NEW && valid_id(a->after.package) && !SAME(a->parent, a->transaction);
        default: return false;
    }
}

static bool setup_inner(const Locations *p, Action *a, PCWSTR parent) {
    Journal j = {0};
    if (!SAME(parent, versions[AU_NEW].product) || !load_journal(p, &j) ||
        j.phase != READY_FOR_INNER || !validate_markers(p, &j) ||
        !COPY(a->parent, j.outer.transaction)) return false;
    a->operation = REMOVE_INNER;
    a->before = j.outer.before;
    a->after = j.outer.after;
    return owns_inner(&j, a);
}

static bool classify(MSIHANDLE session, const Locations *p, Action *a, CheckReason *reason) {
    WCHAR parent[AU_ID] = {0}, old[AU_ID] = {0};
    INSTALLSTATE installed, planned;
    if (MsiGetFeatureStateW(session, L"Pair", &installed, &planned) != ERROR_SUCCESS ||
        !get(session,L"UPGRADINGPRODUCTCODE",parent,AU_ID) ||
        !get(session,L"AURIGAOLD",old,AU_ID)) return false;
    if (parent[0]) return installed == INSTALLSTATE_LOCAL && planned == INSTALLSTATE_ABSENT &&
        setup_inner(p,a,parent);
    if (!journal_absent() || GetFileAttributesW(p->fence) != INVALID_FILE_ATTRIBUTES ||
        GetLastError() != ERROR_FILE_NOT_FOUND) return false;
    if (installed == INSTALLSTATE_LOCAL) {
        if (planned != INSTALLSTATE_LOCAL && planned != INSTALLSTATE_ABSENT && planned != INSTALLSTATE_UNKNOWN)
            return false;
        a->operation = planned == INSTALLSTATE_ABSENT ? REMOVE_PAIR : REPAIR_PAIR;
        a->before = compiled;
    } else {
        if (planned != INSTALLSTATE_LOCAL || !matches(session, L"Installed", L"")) return false;
        if (old[0]) {
            if (a->version != AU_NEW || !SAME(old,versions[AU_OLD].product) ||
                !registered_image(p,AU_OLD,&a->before,reason)) return false;
            a->operation = UPGRADE_PAIR;
        } else a->operation = INSTALL_PAIR;
    }
    if (a->operation != REMOVE_PAIR) a->after = compiled;
    return true;
}

bool prepare_action(MSIHANDLE session, const Locations *p, Action *a, CheckReason *reason) {
    GUID id;
    WCHAR dir[AU_PATH];
    ZeroMemory(a, sizeof(*a));
    a->format = AU_FORMAT;
    a->version = AU_VERSION;
    *reason = CHECK_IDENTITY;
    if (!same_package(session,p) || !matches(session,L"AURIGARECOVER",L"")) return false;
    *reason = CHECK_RESTART;
    if (!healthy(session)) return false;
    *reason = CHECK_PATHS;
    if (!version_dir(p, AU_VERSION, dir) ||
        !target(session,L"LocalAppDataFolder",p->local) || !target(session,L"ProgramMenuFolder",p->menu) ||
        !target(session,L"AuPrograms",p->programs) || !target(session,L"AuRoot",p->root) ||
        !target(session,L"AuVersion",dir) || MsiSetPropertyW(session,L"ARPINSTALLLOCATION",dir) != ERROR_SUCCESS)
        return false;
    *reason = CHECK_REGISTRATION;
    return SUCCEEDED(CoCreateGuid(&id)) && StringFromGUID2(&id, a->transaction, AU_ID) == AU_ID &&
        COPY(a->family,AU_FAMILY) && COPY(a->product,versions[AU_VERSION].product) &&
        COPY(a->package,compiled.package) && COPY(a->sid,p->sid) &&
        classify(session,p,a,reason) && valid_action(a,p) && inspect_layout(p,a,ORIGINAL,true,reason);
}

static const WCHAR hex[] = L"0123456789ABCDEF";
enum { WIRE = 2 * sizeof(Action) + 1 };

bool write_action(MSIHANDLE session, const Action *a) {
    WCHAR encoded[WIRE];
    const BYTE *bytes = (const BYTE *)a;
    for (size_t i = 0; i < sizeof(*a); ++i) {
        encoded[2*i] = hex[bytes[i] >> 4];
        encoded[2*i+1] = hex[bytes[i] & 15];
    }
    encoded[WIRE-1] = 0;
    const PCWSTR keys[] = { L"AuContext", L"AuRollback", L"AuEnter", L"AuFiles", L"AuCommit" };
    for (DWORD i = 0; i < ARRAYSIZE(keys); ++i)
        if (MsiSetPropertyW(session,keys[i],encoded) != ERROR_SUCCESS) return false;
    return true;
}

bool read_action(MSIHANDLE session, const Locations *p, Action *a, bool deferred) {
    WCHAR encoded[WIRE] = {0};
    if (!get(session, deferred ? L"CustomActionData" : L"AuContext", encoded, WIRE) ||
        wcslen(encoded) != WIRE - 1) return false;
    BYTE *bytes = (BYTE *)a;
    for (size_t i = 0; i < sizeof(*a); ++i) {
        PCWSTR high = wcschr(hex, encoded[2*i]), low = wcschr(hex, encoded[2*i+1]);
        if (!high || !low) return false;
        bytes[i] = (BYTE)(((high-hex) << 4) | (low-hex));
    }
    return valid_action(a,p);
}
