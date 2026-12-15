// 只读检查和维护互斥属于执行序列。所有错误均使用固定文本，不回显输入和受管路径。
#include "guard.h"

bool report(MSIHANDLE session, INSTALLMESSAGE kind, PCWSTR message) {
    MSIHANDLE record = MsiCreateRecord(0);
    if (!record) return false;
    bool ok = MsiRecordSetStringW(record,0,message) == ERROR_SUCCESS;
    if (ok) {
        int result = MsiProcessMessage(session,kind,record);
        ok = result != -1 && result != IDCANCEL;
    }
    MsiCloseHandle(record);
    return ok;
}

static UINT status(MSIHANDLE session, bool ok, PCWSTR message) {
    if (ok) {
        (void)report(session,INSTALLMESSAGE_INFO,message);
        return ERROR_SUCCESS;
    }
    (void)report(session,INSTALLMESSAGE_ERROR,
        L"Auriga maintenance blocked. Close both programs and check the user, version and pending restart. "
        L"If cleanup was interrupted, use the original package with AURIGARECOVER=1.");
    return ERROR_INSTALL_FAILURE;
}

AU_EXPORT AuRecover(MSIHANDLE session) {
    WCHAR selected[2] = {0}, parent[2] = {0};
    DWORD count = ARRAYSIZE(selected);
    Locations paths;
    Journal j;
    bool ok = MsiGetPropertyW(session,L"AURIGARECOVER",selected,&count) == ERROR_SUCCESS &&
        !wcscmp(selected,L"1");
    count = ARRAYSIZE(parent);
    ok = ok && MsiGetPropertyW(session,L"UPGRADINGPRODUCTCODE",parent,&count) == ERROR_SUCCESS && !count &&
        locations(&paths) && same_package(session,&paths) && healthy(session) && load_journal(&paths,&j) &&
        valid_action(&j.outer,&paths) && (j.phase == COMMITTED || j.phase == ROLLED_BACK) &&
        finalize_markers(session,&paths,&j.outer,j.phase,true,true);
    if (!ok) return status(session,false,NULL);
    (void)report(session,INSTALLMESSAGE_INFO,L"Auriga verified cleanup completed. No installation requested.");
    // https://learn.microsoft.com/windows/win32/msi/custom-action-return-values
    return ERROR_NO_MORE_ITEMS;
}

AU_EXPORT AuCheck(MSIHANDLE session) {
    Locations paths;
    Action action;
    return status(session,locations(&paths) && prepare_action(session,&paths,&action),
        L"Auriga verified user, directories, registration and occupancy.");
}

AU_EXPORT AuPrepare(MSIHANDLE session) {
    Locations paths;
    Action action = {0};
    bool ok = locations(&paths) && prepare_action(session,&paths,&action);
#ifdef AU_SAMPLE
    ok = ok && action.operation == UPGRADE_PAIR;
#endif
    return status(session,ok && write_action(session,&action), L"Auriga operation identified.");
}

static bool deferred(MSIHANDLE session, Locations *paths, Action *action, MSIRUNMODE mode) {
    return MsiGetMode(session,mode) && locations(paths) && read_action(session,paths,action,true);
}

AU_EXPORT AuEnter(MSIHANDLE session) {
    Locations paths;
    Action action;
    return status(session,deferred(session,&paths,&action,MSIRUNMODE_SCHEDULED) &&
        no_pending_rename() && enter_maintenance(&paths,&action),L"Auriga maintenance marker acquired.");
}

AU_EXPORT AuFiles(MSIHANDLE session) {
    Locations paths;
    Action action;
    Journal j;
    bool ok = deferred(session,&paths,&action,MSIRUNMODE_SCHEDULED) && load_journal(&paths,&j) &&
        validate_markers(&paths,&j) && (action.operation == REMOVE_INNER ?
            (j.phase == INNER_JOINED && owns_inner(&j,&action)) :
            (j.phase == IN_FLIGHT && !memcmp(&j.outer,&action,sizeof(action)))) &&
        layout(&paths,&action,WRITTEN,false);
    return status(session,ok,L"Auriga files and shortcuts verified in script.");
}

static bool immediate(MSIHANDLE session, Locations *paths, Action *action) {
    return locations(paths) && same_package(session,paths) && healthy(session) &&
        read_action(session,paths,action,false);
}

AU_EXPORT AuWritten(MSIHANDLE session) {
    Locations paths;
    Action action;
    return status(session,immediate(session,&paths,&action) && MsiGetMode(session,MSIRUNMODE_ROLLBACKENABLED) &&
        mark_written(&paths,&action),L"Auriga verified state after InstallExecute.");
}

AU_EXPORT AuRetired(MSIHANDLE session) {
    Locations paths;
    Action action;
    return status(session,immediate(session,&paths,&action) && MsiGetMode(session,MSIRUNMODE_ROLLBACKENABLED) &&
        mark_retired(&paths,&action),L"Auriga verified state before finalization.");
}

AU_EXPORT AuCommit(MSIHANDLE session) {
    Locations paths;
    Action action;
    return status(session,deferred(session,&paths,&action,MSIRUNMODE_COMMIT) &&
        finalize_markers(session,&paths,&action,COMMITTED,false,false),
        L"Auriga commit verified. Outer marker retained until finalization.");
}

AU_EXPORT AuRollback(MSIHANDLE session) {
    Locations paths;
    Action action;
    return status(session,deferred(session,&paths,&action,MSIRUNMODE_ROLLBACK) &&
        finalize_markers(session,&paths,&action,ROLLED_BACK,true,false),L"Auriga rollback cleanup completed.");
}

AU_EXPORT AuFinish(MSIHANDLE session) {
    Locations paths;
    Action action;
    return status(session,immediate(session,&paths,&action) &&
        finalize_markers(session,&paths,&action,COMMITTED,true,false),L"Auriga finalized cleanup completed.");
}
