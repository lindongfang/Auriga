// 工程对照只在本次新建目录和进程私有注册表文件中运行。不要链接进 DLL。
// 独立测试直接编译目录守卫和登记实现。替换安装布局与待重启查询，不运行安装操作。
#include "guard.h"
#include <stdio.h>
#include <stdlib.h>

static HKEY hive;
static bool match = true, pending = false;
#define CHECK(expr) do { if (!(expr)) { fprintf(stderr,"guard check failed at %d\n",__LINE__); exit(1); } } while (0)

static LSTATUS open_test_user(REGSAM access, HKEY *result) {
    return RegOpenKeyExW(hive,L"User",0,access,result);
}
static bool fixture_layout(const Locations *p, const Action *a, DWORD stage, bool registration) {
    (void)p; (void)a; (void)stage; (void)registration;
    return match;
}
static bool can_finish(void) { return !pending; }

#include "guard-layout.c"
#include "guard-session.c"
#define RegOpenCurrentUser open_test_user
#include "guard-record.c"
#undef RegOpenCurrentUser

#define layout fixture_layout
#define no_pending_rename can_finish
#include "guard-owner.c"
#undef layout
#undef no_pending_rename

// https://learn.microsoft.com/windows/win32/api/winreg/nf-winreg-regloadappkeyw
static void private_hive(void) {
    CHECK(RegLoadAppKeyW(L"isolated\\fixture.dat", &hive, KEY_ALL_ACCESS, REG_PROCESS_APPKEY, 0) == ERROR_SUCCESS);
    HKEY user;
    CHECK(RegCreateKeyExW(hive,L"User",0,NULL,0,KEY_ALL_ACCESS,NULL,&user,NULL) == ERROR_SUCCESS);
    CHECK(RegCloseKey(user) == ERROR_SUCCESS);
}

static Action operation(const Locations *p, DWORD mode) {
    Action a = {0};
    a.format = AU_FORMAT;
    a.operation = mode;
    a.version = AU_VERSION;
    GUID id;
    CHECK(SUCCEEDED(CoCreateGuid(&id)) && StringFromGUID2(&id,a.transaction,AU_ID) == AU_ID);
    CHECK(COPY(a.family,AU_FAMILY) && COPY(a.product,versions[a.version].product) &&
        COPY(a.package,compiled.package) && COPY(a.sid,p->sid));
    if (mode != REMOVE_PAIR) a.after = compiled;
    if (mode != INSTALL_PAIR) a.before = compiled;
    if (mode == UPGRADE_PAIR) {
        a.before.version = AU_OLD;
        CHECK(COPY(a.before.package,L"{DD518CB0-2F6A-41C6-B178-46A1BEAD0AE5}"));
    }
    CHECK(valid_action(&a,p));
    return a;
}

static Action nested(const Locations *p, Action *outer) {
    Action inner = operation(p,REMOVE_PAIR);
    inner.operation = REMOVE_INNER;
    inner.version = AU_OLD;
    inner.before = outer->before;
    inner.after = outer->after;
    CHECK(COPY(inner.parent,outer->transaction) && COPY(inner.product,versions[AU_OLD].product) &&
        COPY(inner.package,inner.before.package));
    Action wrong = inner;
    CHECK(COPY(wrong.parent,inner.transaction));
    CHECK(!enter_maintenance(p,&wrong));
    CHECK(enter_maintenance(p,&inner) && !enter_maintenance(p,&inner));
    Journal j;
    CHECK(load_journal(p,&j) && j.phase == INNER_JOINED && j.remaining == 7 && validate_markers(p,&j));
    CHECK(!finalize_markers(0,p,&inner,COMMITTED,true,true));
    CHECK(!finalize_markers(0,p,outer,COMMITTED,true,true));
    CHECK(mark_written(p,&inner) && mark_retired(p,&inner));
    CHECK(finalize_markers(0,p,&inner,COMMITTED,true,false));
    CHECK(load_journal(p,&j) && j.phase == INNER_LEFT && j.remaining == 3 && validate_markers(p,&j));
    return inner;
}

static void partial(const Locations *p, const Action *a) {
    Journal j;
    CHECK(load_journal(p,&j));
    j.deleting = OUTER_DIR;
    CHECK(update_journal(&j));
    // 模拟已持久化删除意图，且外层子目录刚删、剩余集合尚未写回。
    WCHAR name[AU_PATH];
    CHECK(FORMAT(name,L"%s\\%s",p->fence,a->transaction));
    CHECK(check_dir(name,&j.outerId,NULL,NULL,true));
    CHECK(validate_markers(p,&j));
    ObjectId replacement;
    CHECK(create_dir(name,&replacement));
    CHECK(!validate_markers(p,&j));
    CHECK(check_dir(name,&replacement,NULL,NULL,true));
}

static void cycle(const Locations *p, DWORD op, DWORD result, bool afterRemoval, bool interrupt) {
    Action a = operation(p,op);
    CHECK(enter_maintenance(p,&a));
    CHECK(!enter_maintenance(p,&a));
    CHECK(!finalize_markers(0,p,&a,COMMITTED,true,true));
    CHECK(mark_written(p,&a));
    if (afterRemoval) {
        Action inner = {0};
        if (op == UPGRADE_PAIR) inner = nested(p,&a);
        CHECK(mark_retired(p,&a));
        if (op == UPGRADE_PAIR && result == ROLLED_BACK) {
            // 内层标识已释放。外层终检后的逆序回调不得误报失败或改写外层。
            Journal before, after;
            CHECK(load_journal(p,&before) && before.phase == VERIFIED);
            CHECK(finalize_markers(0,p,&inner,ROLLED_BACK,true,false));
            CHECK(load_journal(p,&after) && !memcmp(&before,&after,sizeof(before)));
            CHECK(COPY(inner.transaction,a.transaction));
            CHECK(!finalize_markers(0,p,&inner,ROLLED_BACK,true,false));
        }
    }
    if (result == ROLLED_BACK && !interrupt) {
        CHECK(finalize_markers(0,p,&a,result,true,false));
    } else {
        CHECK(finalize_markers(0,p,&a,result,false,false));
        CHECK(!finalize_markers(0,p,&a,result == COMMITTED ? ROLLED_BACK : COMMITTED,true,true));
        Action changed = operation(p,op);
        CHECK(!finalize_markers(0,p,&changed,result,true,true));
        changed = a;
        CHECK(COPY(changed.package,L"{DD518CB0-2F6A-41C6-B178-46A1BEAD0AE5}"));
        CHECK(!finalize_markers(0,p,&changed,result,true,true));
        CHECK(RegCloseKey(hive) == ERROR_SUCCESS);
        private_hive();
        match = false;
        CHECK(!finalize_markers(0,p,&a,result,true,true));
        match = true;
        pending = true;
        CHECK(!finalize_markers(0,p,&a,result,true,true));
        pending = false;
        WCHAR name[AU_PATH];
        ObjectId foreign;
        CHECK(FORMAT(name,L"%s\\foreign",p->fence) && create_dir(name,&foreign));
        CHECK(!finalize_markers(0,p,&a,result,true,true));
        CHECK(check_dir(name,&foreign,NULL,NULL,true));
        if (interrupt) partial(p,&a);
        CHECK(finalize_markers(0,p,&a,result,true,interrupt));
    }
    CHECK(journal_absent() && absent(p->fence));
    CHECK(!finalize_markers(0,p,&a,result,true,true));
}

static void check_occupancy(void) {
    WCHAR path[AU_PATH];
    DWORD size = GetFullPathNameW(L"isolated\\probe.bin", AU_PATH, path, NULL);
    CHECK(size && size < AU_PATH);
    BYTE first[AU_DIGEST], second[AU_DIGEST];
    HANDLE owner = CreateFileW(path,GENERIC_READ | GENERIC_WRITE,FILE_SHARE_READ,NULL,CREATE_NEW,0,NULL);
    DWORD written = 0;
    CHECK(owner != INVALID_HANDLE_VALUE && WriteFile(owner,"test",4,&written,NULL) && written == 4);
    CHECK(!program(path,first));
    CHECK(CloseHandle(owner) && program(path,first) && program(path,second));
    CHECK(!memcmp(first,second,AU_DIGEST));
}

int main(void) {
    CHECK(CreateDirectoryW(L"isolated",NULL));
    check_occupancy();
    private_hive();
    Locations p = {0};
    CHECK(COPY(p.sid,L"isolated-user") && COPY(p.fence,L"isolated\\marker"));
    Action a = operation(&p,INSTALL_PAIR);
    ObjectId unknown;
    CHECK(create_dir(p.fence,&unknown));
    CHECK(!enter_maintenance(&p,&a) && check_dir(p.fence,&unknown,NULL,NULL,true));
    match = false;
    CHECK(!enter_maintenance(&p,&a) && absent(p.fence) && journal_absent());
    match = true;
    cycle(&p,INSTALL_PAIR,COMMITTED,true,false);
    cycle(&p,REPAIR_PAIR,COMMITTED,true,true);
    cycle(&p,REMOVE_PAIR,COMMITTED,true,true);
    cycle(&p,INSTALL_PAIR,ROLLED_BACK,false,false);
    cycle(&p,UPGRADE_PAIR,ROLLED_BACK,false,false);
    cycle(&p,UPGRADE_PAIR,ROLLED_BACK,true,false);
    cycle(&p,UPGRADE_PAIR,COMMITTED,true,true);
    cycle(&p,INSTALL_PAIR,ROLLED_BACK,false,true);
    cycle(&p,REPAIR_PAIR,ROLLED_BACK,true,true);
    cycle(&p,REMOVE_PAIR,ROLLED_BACK,true,true);
    cycle(&p,UPGRADE_PAIR,ROLLED_BACK,true,true);
    CHECK(RegCloseKey(hive) == ERROR_SUCCESS);
    puts("private hive, marker ownership, occupancy, 11 modeled transactions and interrupted release passed");
    return 0;
}
