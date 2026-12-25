// 仅链接到隔离验收包。普通安装程序不编译本单元。停顿点只读本包本次专用测试登记。
#include "guard.h"
#ifndef AU_SAMPLE
#error A trial package is required.
#endif

#if defined(AU_PAUSE) || defined(AU_PAUSECLEANUP)
bool trial_pause(MSIHANDLE session, PCWSTR phase) {
    WCHAR key[AU_PATH], message[AU_PATH];
    if (!FORMAT(key,L"Software\\Auriga\\PackageTrials\\%s",AU_PACKAGE) ||
        !FORMAT(message,L"Auriga trial ready: %s",phase) ||
        !report(session,INSTALLMESSAGE_INFO,message)) return false;
    HKEY user;
    if (RegOpenCurrentUser(KEY_READ,&user) != ERROR_SUCCESS) return false;
    bool released = false;
    ULONGLONG start = GetTickCount64();
    while (GetTickCount64()-start < 180000) {
        DWORD state = 0, size = sizeof(state);
        LSTATUS result = RegGetValueW(user,key,phase,RRF_SUBKEY_WOW6464KEY | RRF_RT_REG_DWORD,NULL,&state,&size);
        if (result == ERROR_SUCCESS) {
            released = state == 1;
            break;
        }
        if (result != ERROR_FILE_NOT_FOUND && result != ERROR_PATH_NOT_FOUND) break;
        Sleep(200);
    }
    RegCloseKey(user);
    return released;
}
#endif

#ifdef AU_PAUSE
AU_EXPORT AuBeforeEnter(MSIHANDLE session) { return trial_pause(session,L"BeforeEnter") ? ERROR_SUCCESS : ERROR_INSTALL_FAILURE; }
AU_EXPORT AuBeforeRetire(MSIHANDLE session) { return trial_pause(session,L"BeforeRetire") ? ERROR_SUCCESS : ERROR_INSTALL_FAILURE; }
AU_EXPORT AuBeforeCommit(MSIHANDLE session) { return trial_pause(session,L"BeforeCommit") ? ERROR_SUCCESS : ERROR_INSTALL_FAILURE; }
#endif
