// 单独的当前用户维护登记，不属于安装组件。只操作这个完整键，拒绝覆盖未知登记。
#include "guard.h"

#define STATE_KEY L"Software\\Auriga\\Maintenance-" AU_FAMILY_BARE
#define STATE_VALUE L"Operation"

static LSTATUS open_current(HKEY *key, REGSAM access, bool create) {
    HKEY user;
    LSTATUS status = RegOpenCurrentUser(create ? KEY_READ | KEY_CREATE_SUB_KEY : KEY_READ, &user);
    if (status != ERROR_SUCCESS) return status;
    if (create) {
        DWORD disposition = 0;
        status = RegCreateKeyExW(user,STATE_KEY,0,NULL,REG_OPTION_NON_VOLATILE,
            access | KEY_WOW64_64KEY,NULL,key,&disposition);
        if (status == ERROR_SUCCESS && disposition != REG_CREATED_NEW_KEY) {
            RegCloseKey(*key);
            status = ERROR_ALREADY_EXISTS;
        }
    } else status = RegOpenKeyExW(user,STATE_KEY,REG_OPTION_OPEN_LINK,access | KEY_WOW64_64KEY,key);
    RegCloseKey(user);
    return status;
}

bool journal_absent(void) {
    HKEY key;
    LSTATUS status = open_current(&key, KEY_READ, false);
    if (status == ERROR_SUCCESS) RegCloseKey(key);
    return status == ERROR_FILE_NOT_FOUND || status == ERROR_PATH_NOT_FOUND;
}

static bool single_value(HKEY key, DWORD values) {
    DWORD children = 0, count = 0;
    return RegQueryInfoKeyW(key,NULL,NULL,NULL,&children,NULL,NULL,&count,NULL,NULL,NULL,NULL) == ERROR_SUCCESS &&
        !children && count == values;
}

static bool existing(HKEY key, Journal *j) {
    DWORD size = sizeof(*j);
    return single_value(key,1) && RegGetValueW(key,NULL,STATE_VALUE,RRF_RT_REG_BINARY,NULL,j,&size) == ERROR_SUCCESS &&
        size == sizeof(*j);
}

static bool persist(HKEY key, const Journal *j) {
    Journal readback;
    return RegSetValueExW(key,STATE_VALUE,0,REG_BINARY,(const BYTE *)j,sizeof(*j)) == ERROR_SUCCESS &&
        RegFlushKey(key) == ERROR_SUCCESS && existing(key,&readback) && !memcmp(&readback,j,sizeof(*j));
}

bool create_journal(const Journal *j) {
    HKEY key;
    if (open_current(&key,KEY_READ | KEY_SET_VALUE,true) != ERROR_SUCCESS) return false;
    bool ok = single_value(key,0) && persist(key,j);
    if (!ok) {
        HKEY user;
        if (RegOpenCurrentUser(KEY_WRITE,&user) == ERROR_SUCCESS) {
            if (single_value(key,0)) (void)RegDeleteKeyExW(user,STATE_KEY,KEY_WOW64_64KEY,0);
            RegCloseKey(user);
        }
    }
    RegCloseKey(key);
    return ok;
}

bool update_journal(const Journal *j) {
    HKEY key;
    if (open_current(&key,KEY_READ | KEY_SET_VALUE,false) != ERROR_SUCCESS) return false;
    Journal previous;
    bool ok = existing(key,&previous) && !memcmp(&previous.outer,&j->outer,sizeof(Action)) &&
        !memcmp(&previous.rootId,&j->rootId,sizeof(ObjectId)) &&
        !memcmp(&previous.outerId,&j->outerId,sizeof(ObjectId)) &&
        (!previous.inner[0] || (!memcmp(previous.inner,j->inner,sizeof(j->inner)) &&
            !memcmp(&previous.innerId,&j->innerId,sizeof(ObjectId)))) && persist(key,j);
    RegCloseKey(key);
    return ok;
}

bool load_journal(const Locations *p, Journal *j) {
    HKEY key;
    if (open_current(&key,KEY_READ,false) != ERROR_SUCCESS) return false;
    bool ok = existing(key,j);
    RegCloseKey(key);
    if (!ok) return false;
    const Action *a = &j->outer;
    if (a->format != AU_FORMAT || a->sid[AU_USER-1] || wcscmp(a->sid,p->sid) ||
        a->version < AU_OLD || a->version > AU_NEW || a->parent[0] ||
        !valid_id(a->family) || !SAME(a->family,AU_FAMILY) ||
        !valid_id(a->product) || !SAME(a->product,versions[a->version].product) ||
        !valid_id(a->transaction) || !valid_id(a->package) ||
        a->operation < INSTALL_PAIR || a->operation > REMOVE_PAIR ||
        j->phase < IN_FLIGHT || j->phase > ROLLED_BACK ||
        (j->inner[0] && (!valid_id(j->inner) || SAME(a->transaction,j->inner) ||
            a->operation != UPGRADE_PAIR)) ||
        (j->remaining & ~7u) || (j->deleting && (!(j->deleting & j->remaining) ||
            (j->deleting & (j->deleting - 1))))) return false;
    if (a->version == AU_VERSION) return valid_action(a,p);
    // 只有移除旧版的内层可以读取新版的进行中记录。其余入口还须核实本包与外层的对应关系。
    return AU_VERSION == AU_OLD && a->version == AU_NEW && a->operation == UPGRADE_PAIR &&
        a->before.version == AU_OLD && a->after.version == AU_NEW &&
        valid_id(a->before.package) && valid_id(a->after.package) && SAME(a->package,a->after.package);
}

bool owns_inner(const Journal *j, const Action *a) {
    return a->operation == REMOVE_INNER && j->outer.operation == UPGRADE_PAIR &&
        j->outer.version == AU_NEW && a->version == AU_OLD && SAME(a->parent,j->outer.transaction) &&
        !memcmp(&a->before,&j->outer.before,sizeof(Image)) && !memcmp(&a->after,&j->outer.after,sizeof(Image)) &&
        (!j->inner[0] || SAME(j->inner,a->transaction));
}

bool clear_journal(const Journal *j) {
    if (j->remaining || j->deleting || (j->phase != COMMITTED && j->phase != ROLLED_BACK)) return false;
    HKEY key, user = NULL;
    if (open_current(&key,KEY_READ | DELETE,false) != ERROR_SUCCESS) return false;
    Journal previous;
    bool ok = existing(key,&previous) && !memcmp(j,&previous,sizeof(*j)) &&
        RegOpenCurrentUser(KEY_WRITE,&user) == ERROR_SUCCESS;
    if (ok) {
        ok = RegDeleteKeyExW(user,STATE_KEY,KEY_WOW64_64KEY,0) == ERROR_SUCCESS;
        RegCloseKey(user);
    }
    RegCloseKey(key);
    return ok && journal_absent();
}
