// 物理目录按卷和文件标识核对。始终只删已核对的空目录，不按名称递归清理。
#include "guard.h"

static bool absent(PCWSTR dir) {
    if (GetFileAttributesW(dir) != INVALID_FILE_ATTRIBUTES) return false;
    DWORD code = GetLastError();
    return code == ERROR_FILE_NOT_FOUND || code == ERROR_PATH_NOT_FOUND;
}

static bool identify(HANDLE h, ObjectId *out) {
    BY_HANDLE_FILE_INFORMATION info;
    if (!GetFileInformationByHandle(h,&info) ||
        (info.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT)) != FILE_ATTRIBUTE_DIRECTORY)
        return false;
    out->volume = info.dwVolumeSerialNumber;
    out->high = info.nFileIndexHigh;
    out->low = info.nFileIndexLow;
    return out->high || out->low;
}

static HANDLE directory_handle(PCWSTR dir, bool remove) {
    return CreateFileW(dir, FILE_READ_ATTRIBUTES | (remove ? DELETE : 0),
        FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, OPEN_EXISTING,
        FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT, NULL);
}

static bool create_dir(PCWSTR path, ObjectId *id) {
    if (!CreateDirectoryW(path, NULL)) return false;
    HANDLE h = directory_handle(path,false);
    if (h == INVALID_HANDLE_VALUE) return false;
    bool ok = identify(h,id);
    return CloseHandle(h) && ok;
}

static bool contents(PCWSTR dir, PCWSTR outer, PCWSTR inner) {
    WCHAR pattern[AU_PATH];
    if (!FORMAT(pattern,L"%s\\*",dir)) return false;
    WIN32_FIND_DATAW entry;
    HANDLE scan = FindFirstFileW(pattern,&entry);
    if (scan == INVALID_HANDLE_VALUE) return GetLastError() == ERROR_FILE_NOT_FOUND && !outer && !inner;
    bool ok = true;
    do {
        PCWSTR s = entry.cFileName;
        if (!wcscmp(s,L".") || !wcscmp(s,L"..")) continue;
        if (outer && !wcscmp(s,outer)) outer = NULL;
        else if (inner && !wcscmp(s,inner)) inner = NULL;
        else { ok = false; break; }
    } while (FindNextFileW(scan,&entry));
    ok = ok && GetLastError() == ERROR_NO_MORE_FILES && !outer && !inner;
    return FindClose(scan) && ok;
}

static bool check_dir(PCWSTR path, const ObjectId *expected, PCWSTR outer, PCWSTR inner, bool remove) {
    HANDLE h = directory_handle(path, remove);
    if (h == INVALID_HANDLE_VALUE) return false;
    ObjectId found;
    bool ok = identify(h,&found) && !memcmp(&found,expected,sizeof(found)) && contents(path,outer,inner);
    if (ok && remove) {
        FILE_DISPOSITION_INFO info = { TRUE };
        ok = SetFileInformationByHandle(h, FileDispositionInfo, &info, sizeof(info)) != FALSE;
    }
    return CloseHandle(h) && ok && (!remove || absent(path));
}

static DWORD next_dir(const Journal *j) {
    if (j->remaining & INNER_DIR) return INNER_DIR;
    if (j->remaining & OUTER_DIR) return OUTER_DIR;
    return j->remaining & ROOT_DIR;
}

static bool select_dir(const Locations *p, const Journal *j, DWORD bit, PWSTR path, const ObjectId **id) {
    if (bit == ROOT_DIR) {
        *id = &j->rootId;
        return SUCCEEDED(StringCchCopyW(path,AU_PATH,p->fence));
    }
    bool inner = bit == INNER_DIR;
    PCWSTR name = inner ? j->inner : j->outer.transaction;
    *id = inner ? &j->innerId : &j->outerId;
    return valid_id(name) && SUCCEEDED(StringCchPrintfW(path,AU_PATH,L"%s\\%s",p->fence,name));
}

bool validate_markers(const Locations *p, const Journal *j) {
    if ((j->remaining != 7 && j->remaining != 3 && j->remaining != 1 && j->remaining) ||
        (j->deleting && j->deleting != next_dir(j)) ||
        (j->phase < COMMITTED && ((j->remaining & 3) != 3 || j->deleting & 3))) return false;
    if (!j->remaining || (j->deleting == ROOT_DIR && absent(p->fence))) return absent(p->fence);
    DWORD actual = j->remaining;
    for (DWORD bit = OUTER_DIR; bit <= INNER_DIR; bit *= 2) {
        if (!(actual & bit)) continue;
        WCHAR path[AU_PATH];
        const ObjectId *id;
        if (!select_dir(p,j,bit,path,&id)) return false;
        if (j->deleting == bit && absent(path)) actual &= ~bit;
        else if (!check_dir(path,id,NULL,NULL,false)) return false;
    }
    return check_dir(p->fence,&j->rootId,(actual & OUTER_DIR) ? j->outer.transaction : NULL,
        (actual & INNER_DIR) ? j->inner : NULL,false);
}

// 每步先保存即将删除的唯一条目，再按原句柄置删除标记。中断重开只容许该一项已消失。
static bool release_one(const Locations *p, Journal *j, bool recovery) {
    (void)recovery;
    if (!validate_markers(p,j)) return false;
    DWORD bit = next_dir(j);
    WCHAR path[AU_PATH];
    const ObjectId *id;
    if (!bit || !select_dir(p,j,bit,path,&id)) return false;
    bool continuing = j->deleting == bit;
    if (!continuing) {
        j->deleting = bit;
        if (!update_journal(j)) return false;
    }
    if (!(continuing && absent(path)) && !check_dir(path,id,NULL,NULL,true)) return false;
#ifdef AU_ROOTGAP
    if (bit == ROOT_DIR && !recovery) return false;
#endif
    j->deleting = 0;
    j->remaining &= ~bit;
    return update_journal(j) && validate_markers(p,j);
}

static bool outer_enter(const Locations *p, const Action *a) {
    Journal j = {0};
    j.outer = *a;
    j.phase = IN_FLIGHT;
    j.remaining = ROOT_DIR | OUTER_DIR;
    WCHAR outer[AU_PATH];
    if (!journal_absent() || !FORMAT(outer,L"%s\\%s",p->fence,a->transaction) ||
        !create_dir(p->fence,&j.rootId)) return false;
#ifdef AU_REFUSECHILD
    (void)check_dir(p->fence,&j.rootId,NULL,NULL,true);
    return false;
#else
    if (!create_dir(outer,&j.outerId)) {
        (void)check_dir(p->fence,&j.rootId,NULL,NULL,true);
        return false;
    }
    if (validate_markers(p,&j) && layout(p,a,ORIGINAL,false) && create_journal(&j)) return true;
    // 原进程可能先于维护标识取得映像。此时文件操作尚未开始，只释放刚建立的对象。
    if (journal_absent() && check_dir(outer,&j.outerId,NULL,NULL,true))
        (void)check_dir(p->fence,&j.rootId,NULL,NULL,true);
    return false;
#endif
}

bool enter_maintenance(const Locations *p, const Action *a) {
    if (a->operation != REMOVE_INNER) return outer_enter(p,a);
    Journal j;
    WCHAR path[AU_PATH];
    if (!load_journal(p,&j) || j.phase != READY_FOR_INNER || j.inner[0] || !owns_inner(&j,a) ||
        !validate_markers(p,&j) || !COPY(j.inner,a->transaction) ||
        !FORMAT(path,L"%s\\%s",p->fence,j.inner) || !create_dir(path,&j.innerId)) return false;
    j.remaining |= INNER_DIR;
    j.phase = INNER_JOINED;
    if (validate_markers(p,&j) && layout(p,a,ORIGINAL,false) && update_journal(&j)) return true;
    Journal old;
    if (load_journal(p,&old) && old.phase == READY_FOR_INNER && !old.inner[0])
        (void)check_dir(path,&j.innerId,NULL,NULL,true);
    return false;
}

static bool paired(const Locations *p, const Action *a, Journal *j) {
    if (!load_journal(p,j) || !validate_markers(p,j)) return false;
    return a->operation == REMOVE_INNER ? owns_inner(j,a) : !memcmp(&j->outer,a,sizeof(*a));
}

bool mark_written(const Locations *p, const Action *a) {
    Journal j;
    if (!paired(p,a,&j) || !layout(p,a,WRITTEN,true)) return false;
    if (a->operation == REMOVE_INNER) return j.phase == INNER_JOINED;
    if (j.phase != IN_FLIGHT) return false;
    if (a->operation == UPGRADE_PAIR) {
        j.phase = READY_FOR_INNER;
        return update_journal(&j);
    }
    return true;
}

bool mark_retired(const Locations *p, const Action *a) {
    Journal j;
    if (!paired(p,a,&j) || !layout(p,a,RETIRED,true)) return false;
    if (a->operation == REMOVE_INNER) return j.phase == INNER_JOINED;
    if (j.phase != (DWORD)(a->operation == UPGRADE_PAIR ? INNER_LEFT : IN_FLIGHT)) return false;
    j.phase = VERIFIED;
    return update_journal(&j);
}

static bool can_rollback_commit(const Journal *journal, DWORD direction, bool release) {
    return direction == ROLLED_BACK && release && journal->phase == COMMITTED &&
        journal->remaining == (ROOT_DIR | OUTER_DIR) && !journal->deleting;
}

static bool inner_exit(const Locations *p, const Action *a, Journal *j, DWORD direction, bool release) {
    // 外层终检通过后仍可能因未提交的后续操作回滚。内层正常退出时已释放自己的
    // 标识，只有同一次内层的后续通知可以空操作返回，不替外层记录方向或清理。
    if ((j->phase == INNER_LEFT || j->phase == VERIFIED || can_rollback_commit(j,direction,release)) &&
        !(j->remaining & INNER_DIR))
        return j->inner[0] && SAME(j->inner,a->transaction);
    if (j->phase == READY_FOR_INNER && !j->inner[0]) return direction == ROLLED_BACK;
    if (j->phase != INNER_JOINED || !(j->remaining & INNER_DIR) ||
        !layout(p,a,direction == ROLLED_BACK ? RESTORED : FINAL_STATE,true)) return false;
    if (!release) return true;
    if (!release_one(p,j,false)) return false;
    j->phase = INNER_LEFT;
    return update_journal(j);
}

// 只有外层提交脚本或最后执行的回滚操作能记录方向。恢复只认已有完成记录。
bool finalize_markers(MSIHANDLE session, const Locations *p, const Action *a,
                       DWORD direction, bool release, bool recovery) {
    (void)session;
    if (direction != ROLLED_BACK && direction != COMMITTED) return false;
    if (direction == ROLLED_BACK && !recovery && journal_absent() && absent(p->fence)) return true;
    Journal j;
    if (!paired(p,a,&j) || !no_pending_rename()) return false;
    if (a->operation == REMOVE_INNER) return !recovery && inner_exit(p,a,&j,direction,release);
    DWORD stage = direction == ROLLED_BACK ? RESTORED : FINAL_STATE;
    if (!layout(p,a,stage,true)) return false;
    if (recovery || (direction == COMMITTED && release)) {
        if (j.phase != direction) return false;
    } else {
        if (j.phase >= COMMITTED && !can_rollback_commit(&j,direction,release)) return false;
        if (direction == COMMITTED && j.phase != VERIFIED) return false;
        j.phase = direction;
        if (!update_journal(&j)) return false;
    }
    if (!release) return true;
#ifdef AU_RETAIN
    if (!recovery) return false;
#endif
#ifdef AU_PAUSECLEANUP
    if (!recovery && !trial_pause(session,L"BeforeCleanup")) return false;
#endif
    while (j.remaining) {
        if (!release_one(p,&j,recovery)) return false;
#ifdef AU_PARTIAL
        if (!recovery) return false;
#endif
    }
#ifdef AU_CLEARFAILURE
    if (!recovery) return false;
#endif
    return clear_journal(&j);
}
