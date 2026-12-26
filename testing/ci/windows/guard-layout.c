// 核对安装目录、组件登记、程序字节、快捷方式和文件占用。没有进程控制操作。
#include "guard.h"
#include <bcrypt.h>
#include <restartmanager.h>
#include <sddl.h>
#include <shlobj.h>

const Version versions[3] = { {0}, AU_PREVIOUS, AU_CURRENT };
const Image compiled = { AU_VERSION, AU_PACKAGE, { AU_NODE_HASH, AU_DESKTOP_HASH } };

bool valid_id(PCWSTR s) {
    if (s[0] != L'{' || s[37] != L'}' || s[38]) return false;
    for (int i = 1; i < 37; ++i) {
        if (i == 9 || i == 14 || i == 19 || i == 24) {
            if (s[i] != L'-') return false;
        } else if (!((s[i] >= L'A' && s[i] <= L'F') || (s[i] >= L'0' && s[i] <= L'9'))) return false;
    }
    return true;
}

static bool absent_error(DWORD code) {
    return code == ERROR_PATH_NOT_FOUND || code == ERROR_FILE_NOT_FOUND;
}

static bool directory(PCWSTR path, bool optional) {
    DWORD a = GetFileAttributesW(path);
    if (a == INVALID_FILE_ATTRIBUTES) return optional && absent_error(GetLastError());
    return (a & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DIRECTORY)) == FILE_ATTRIBUTE_DIRECTORY;
}

static bool known(const KNOWNFOLDERID *key, HANDLE user, PWSTR output) {
    PWSTR value = NULL;
    HRESULT hr = SHGetKnownFolderPath(key, KF_FLAG_DEFAULT, user, &value);
    bool ok = SUCCEEDED(hr) && value && value[0] && value[1] == L':' && value[2] == L'\\' &&
        SUCCEEDED(StringCchCopyW(output, AU_PATH, value)) && directory(output, false);
    CoTaskMemFree(value);
    return ok;
}

bool locations(Locations *p) {
    HANDLE token = NULL;
    DWORD access = TOKEN_QUERY | TOKEN_IMPERSONATE | TOKEN_DUPLICATE;
    BOOL impersonating = OpenThreadToken(GetCurrentThread(), access, TRUE, &token);
    if (!impersonating) {
        if (GetLastError() != ERROR_NO_TOKEN || !OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &token))
            return false;
    }
    HANDLE folderUser = impersonating ? token : NULL;
    DWORD needed = 0;
    union { TOKEN_USER user; BYTE buffer[sizeof(TOKEN_USER) + SECURITY_MAX_SID_SIZE]; } info;
    PWSTR sid = NULL;
    bool ok = GetTokenInformation(token, TokenUser, &info, sizeof(info), &needed) &&
        !IsWellKnownSid(info.user.User.Sid, WinLocalSystemSid) &&
        !IsWellKnownSid(info.user.User.Sid, WinLocalServiceSid) &&
        !IsWellKnownSid(info.user.User.Sid, WinNetworkServiceSid) &&
        ConvertSidToStringSidW(info.user.User.Sid, &sid) && COPY(p->sid, sid) &&
        known(&FOLDERID_LocalAppData, folderUser, p->local) && known(&FOLDERID_Programs, folderUser, p->menu) &&
        FORMAT(p->programs, L"%s\\Programs", p->local) && FORMAT(p->root, L"%s\\Auriga", p->programs) &&
        FORMAT(p->fence, L"%s\\.auriga-msi-%s", p->local, AU_FAMILY_BARE) &&
        directory(p->programs, true) && directory(p->root, true);
    if (sid) LocalFree(sid);
    CloseHandle(token);
    return ok;
}

bool version_dir(const Locations *p, DWORD v, PWSTR dir) {
    return (v == AU_OLD || v == AU_NEW) &&
        SUCCEEDED(StringCchPrintfW(dir, AU_PATH, L"%s\\%s", p->root, versions[v].version)) &&
        directory(dir, true);
}

static bool sha256(HANDLE file, BYTE *output) {
    BCRYPT_ALG_HANDLE alg = NULL;
    BCRYPT_HASH_HANDLE hash = NULL;
    bool ok = BCryptOpenAlgorithmProvider(&alg, BCRYPT_SHA256_ALGORITHM, NULL, 0) >= 0 &&
        BCryptCreateHash(alg, &hash, NULL, 0, NULL, 0, 0) >= 0;
    BYTE buffer[16384];
    while (ok) {
        DWORD count = 0;
        ok = ReadFile(file, buffer, sizeof(buffer), &count, NULL) != 0;
        if (!ok || !count) break;
        ok = BCryptHashData(hash, buffer, count, 0) >= 0;
    }
    if (ok) ok = BCryptFinishHash(hash, output, AU_DIGEST, 0) >= 0;
    if (hash) BCryptDestroyHash(hash);
    if (alg) BCryptCloseAlgorithmProvider(alg, 0);
    return ok;
}

// https://learn.microsoft.com/windows/win32/api/restartmanager/nf-restartmanager-rmgetlist
static bool available(PCWSTR file, bool *busy) {
    WCHAR key[CCH_RM_SESSION_KEY + 1] = {0};
    DWORD session = 0, reboot = 0;
    if (RmStartSession(&session, 0, key) != ERROR_SUCCESS) return false;
    UINT need = 0, count = 0;
    DWORD status = RmRegisterResources(session, 1, &file, 0, NULL, 0, NULL);
    if (status == ERROR_SUCCESS) status = RmGetList(session, &need, &count, NULL, &reboot);
    if (RmEndSession(session) != ERROR_SUCCESS) return false;
    *busy = status == ERROR_MORE_DATA && need > 0;
    return status == ERROR_SUCCESS && !need && !count && !reboot;
}

static bool regular(PCWSTR path, bool present) {
    DWORD a = GetFileAttributesW(path);
    if (!present) return a == INVALID_FILE_ATTRIBUTES && absent_error(GetLastError());
    return a != INVALID_FILE_ATTRIBUTES && !(a & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DIRECTORY));
}

static bool program(PCWSTR path, BYTE *digest, bool *busy) {
    *busy = false;
    if (!available(path,busy)) return false;
    // OPEN_EXISTING 且不写。和入口只共享读的自持句柄冲突。检查期间不允许另一方再占用。
    HANDLE file = CreateFileW(path, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING,
        FILE_FLAG_OPEN_REPARSE_POINT, NULL);
    if (file == INVALID_HANDLE_VALUE) {
        *busy = GetLastError() == ERROR_SHARING_VIOLATION;
        return false;
    }
    BY_HANDLE_FILE_INFORMATION info;
    WCHAR actual[AU_PATH + 4];
    DWORD len = GetFinalPathNameByHandleW(file, actual, ARRAYSIZE(actual), FILE_NAME_NORMALIZED);
    bool ok = len > 4 && len < ARRAYSIZE(actual) && wcsncmp(actual, L"\\\\?\\", 4) == 0 &&
        SAME(actual + 4, path) && GetFileInformationByHandle(file, &info) &&
        !(info.dwFileAttributes & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DIRECTORY)) &&
        info.nNumberOfLinks == 1 && sha256(file, digest);
    return CloseHandle(file) && ok;
}

static bool shortcut(PCWSTR file, PCWSTR expected) {
    HRESULT init = CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    if (FAILED(init) && init != RPC_E_CHANGED_MODE) return false;
    IShellLinkW *link = NULL;
    IPersistFile *persist = NULL;
    WCHAR target[AU_PATH] = {0}, args[AU_PATH] = {0};
    bool ok = SUCCEEDED(CoCreateInstance(&CLSID_ShellLink, NULL, CLSCTX_INPROC_SERVER, &IID_IShellLinkW, (void **)&link)) &&
        SUCCEEDED(IShellLinkW_QueryInterface(link, &IID_IPersistFile, (void **)&persist)) &&
        SUCCEEDED(IPersistFile_Load(persist, file, STGM_READ)) &&
        IShellLinkW_GetPath(link, target, AU_PATH, NULL, SLGP_RAWPATH) == S_OK && SAME(target, expected) &&
        SUCCEEDED(IShellLinkW_GetArguments(link, args, AU_PATH)) && !args[0];
    if (persist) IPersistFile_Release(persist);
    if (link) IShellLinkW_Release(link);
    if (SUCCEEDED(init)) CoUninitialize();
    return ok;
}

static bool product_field(PCWSTR product, PCWSTR field, PWSTR value, DWORD cap) {
    return MsiGetProductInfoExW(product, NULL, MSIINSTALLCONTEXT_USERUNMANAGED, field, value, &cap) == ERROR_SUCCESS &&
        cap > 0 && value[0];
}

static bool registration(DWORD v, PCWSTR dir, Image *present) {
    const Version *version = &versions[v];
    WCHAR value[AU_PATH] = {0};
    DWORD size = ARRAYSIZE(value);
    UINT state = MsiGetProductInfoExW(version->product, NULL, MSIINSTALLCONTEXT_USERUNMANAGED,
        INSTALLPROPERTY_PRODUCTSTATE, value, &size);
    if (!present) return state == ERROR_UNKNOWN_PRODUCT;
    if (state != ERROR_SUCCESS || wcscmp(value, L"5") ||
        !product_field(version->product, INSTALLPROPERTY_VERSIONSTRING, value, ARRAYSIZE(value)) ||
        wcscmp(value, version->version) ||
        !product_field(version->product, INSTALLPROPERTY_PACKAGECODE, present->package, AU_ID) ||
        !valid_id(present->package) ||
        !product_field(version->product, INSTALLPROPERTY_INSTALLLOCATION, value, ARRAYSIZE(value))) return false;
    size_t length = wcslen(value);
    if (value[length - 1] == L'\\') value[length - 1] = 0;
    return SAME(value, dir);
}

static bool component(DWORD v, int i, PCWSTR path, bool present) {
    WCHAR key[AU_PATH], value[AU_PATH] = {0};
    const Version *version = &versions[v];
    const WCHAR *componentId = i ? version->desktopComponent : version->nodeComponent;
    DWORD size = ARRAYSIZE(value);
    INSTALLSTATE state = MsiGetComponentPathExW(version->product, componentId, NULL,
        MSIINSTALLCONTEXT_USERUNMANAGED, value, &size);
    // 组件键是当前用户的注册表项。组件状态和实际程序位置分别检查。
    if (present ? (state != INSTALLSTATE_LOCAL || !size) :
        (state != INSTALLSTATE_UNKNOWN && state != INSTALLSTATE_ABSENT)) return false;
    if (!FORMAT(key, L"Software\\Auriga\\Packages\\%s", version->version)) return false;
    HKEY user;
    if (RegOpenCurrentUser(KEY_READ, &user) != ERROR_SUCCESS) return false;
    size = sizeof(value);
    LSTATUS code = RegGetValueW(user, key, i ? L"Desktop" : L"Node",
        RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY, NULL, value, &size);
    RegCloseKey(user);
    if (!present) return code == ERROR_FILE_NOT_FOUND || code == ERROR_PATH_NOT_FOUND;
    return code == ERROR_SUCCESS && size == (wcslen(value) + 1) * sizeof(WCHAR) && SAME(value, path);
}

static bool inspect(const Locations *p, DWORD v, Image *image, bool registrations, CheckReason *reason) {
    WCHAR dir[AU_PATH], programPath[AU_PATH], link[AU_PATH];
    *reason = CHECK_PATHS;
    if (!version_dir(p, v, dir) || !FORMAT(link, L"%s\\Auriga %s.lnk", p->menu, versions[v].version) ||
        !regular(link, image != NULL)) return false;
    *reason = CHECK_REGISTRATION;
    if (registrations && !registration(v, dir, image)) return false;
    for (int i = 0; i < 2; ++i) {
        *reason = CHECK_PATHS;
        if (!FORMAT(programPath, L"%s\\%s", dir, i ? L"auri-desktop.exe" : L"auri.exe") ||
            !regular(programPath, image != NULL)) return false;
        *reason = CHECK_REGISTRATION;
        if (registrations && !component(v, i, programPath, image != NULL)) return false;
        bool busy;
        if (image && !program(programPath, image->digest[i], &busy)) {
            *reason = !busy ? CHECK_UNKNOWN : (i ? CHECK_DESKTOP_BUSY : CHECK_NODE_BUSY);
            return false;
        }
    }
    *reason = CHECK_PATHS;
    return !image || shortcut(link, programPath);
}

bool registered_image(const Locations *p, DWORD which, Image *out, CheckReason *reason) {
    ZeroMemory(out, sizeof(*out));
    out->version = which;
    return inspect(p, which, out, true, reason);
}

static bool related(DWORD wanted) {
    DWORD found = 0;
    for (DWORD n = 0; n < 3; ++n) {
        WCHAR code[AU_ID] = {0};
        UINT status = MsiEnumRelatedProductsW(AU_FAMILY, 0, n, code);
        if (status == ERROR_NO_MORE_ITEMS) return found == wanted;
        if (status != ERROR_SUCCESS) return false;
        DWORD bit = SAME(code, versions[AU_OLD].product) ? AU_OLD : SAME(code, versions[AU_NEW].product) ? AU_NEW : 0;
        if (!bit || (found & bit)) return false;
        found |= bit;
    }
    return false;
}

// ORIGINAL 只允许原组合。外层升级在新文件落地和旧版移除之间同时校验两版。
// 内层移除在同一阶段只移走自己的旧版，外层新版始终保持完整。
bool inspect_layout(const Locations *p, const Action *a, DWORD stage, bool registrations, CheckReason *reason) {
    const Image *expected[3] = {0};
    bool before = stage == ORIGINAL || stage == RESTORED;
    if (before || (stage == WRITTEN && a->operation == UPGRADE_PAIR))
        expected[a->before.version] = &a->before;
    if (!before || a->operation == REMOVE_INNER)
        expected[a->after.version] = &a->after;
    DWORD wanted = 0;
    for (DWORD v = AU_OLD; v <= AU_NEW; ++v) {
        Image actual = {0};
        actual.version = v;
        if (!inspect(p, v, expected[v] ? &actual : NULL, registrations,reason)) return false;
        *reason = CHECK_REGISTRATION;
        if (expected[v]) {
            wanted |= v;
            if (memcmp(actual.digest, expected[v]->digest, sizeof(actual.digest)) ||
                (registrations && !SAME(actual.package, expected[v]->package))) return false;
        }
    }
    return !registrations || related(wanted);
}

bool layout(const Locations *p, const Action *a, DWORD stage, bool registrations) {
    CheckReason reason;
    return inspect_layout(p,a,stage,registrations,&reason);
}
