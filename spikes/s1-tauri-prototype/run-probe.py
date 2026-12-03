import argparse
import json
import os
from pathlib import Path
import platform
import re
import secrets
import shutil
import subprocess
import tempfile
import time


REPO = Path(__file__).resolve().parents[2]
SPIKE = Path(__file__).resolve().parent
SUFFIX = '.exe' if os.name == 'nt' else ''


def cargo_artifact(args, name, env):
    proc = subprocess.Popen(
        ['cargo', *args, '--locked', '--message-format=json'],
        cwd=REPO, env=env, stdout=subprocess.PIPE, encoding='utf-8',
    )
    executable = None
    with proc.stdout:
        for line in proc.stdout:
            item = json.loads(line)
            if item.get('reason') == 'compiler-message':
                print(item['message'].get('rendered') or '', end='', flush=True)
            if item.get('reason') == 'compiler-artifact' and item['target']['name'] == name:
                executable = item.get('executable') or executable
    if proc.wait() or not executable:
        raise RuntimeError(f'Cargo did not produce {name}')
    return Path(executable).resolve(strict=True)


def build(gui):
    env = dict(os.environ, CARGO_TARGET_DIR=str(REPO / 'target' / 's1-headless'))
    host = ['--release', '-p', 'auriga-host', '--features', 's1-topology-probe']
    mock = cargo_artifact(
        ['test', *host, '--test', 'mock_acp_harness', '--no-run'], 'mock_acp_harness', env,
    )
    auri = cargo_artifact(
        ['build', *host, '--bin', 'auri'],
        'auri', env,
    )
    peer = cargo_artifact(
        ['build', '--release', '--manifest-path', str(SPIKE / 'Cargo.toml'), '--bins'], 's1-peer', env,
    )
    other = peer.with_name(f's1-other{SUFFIX}')
    if gui:
        peer = cargo_artifact(
            ['build', '--release', '--manifest-path', str(SPIKE / 'gui' / 'Cargo.toml')],
            'auriga-s1-tauri-gui', env,
        )
    return auri, mock, peer, other


def run_json(args, env):
    try:
        result = subprocess.run(args, cwd=REPO, env=env, check=False, timeout=45,
                                capture_output=True, encoding='utf-8', errors='replace')
    except subprocess.TimeoutExpired as error:
        diagnostics = (error.stderr or b'').decode('utf-8', errors='replace').strip()
        raise RuntimeError(f'{Path(args[0]).name} timed out after {error.timeout}s: {diagnostics}') from error
    if result.returncode != 0:
        raise RuntimeError(f'{Path(args[0]).name} exited {result.returncode}: {result.stderr.strip()}')
    return json.loads(result.stdout)


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def codesign_probe(peer, report):
    if platform.system() != 'Darwin':
        return
    # Sign a copy. The binary used by the process path test keeps its linker-provided signature.
    with tempfile.TemporaryDirectory(prefix='auriga-s1-sign-') as temp:
        copy = Path(temp) / peer.name
        shutil.copy2(peer, copy)
        commands = [
            ('linked_image_verify', ['--verify', '--strict', peer]),
            ('adhoc_sign', ['--force', '--sign', '-', copy]),
            ('adhoc_verify', ['--verify', '--strict', copy]),
            ('anchor_apple_generic_verify', ['--verify', '-R=anchor apple generic', copy]),
        ]
        for name, args in commands:
            result = subprocess.run(['/usr/bin/codesign', *args], capture_output=True, text=True, timeout=8)
            report[name] = {'exit_code': result.returncode}


def start_probe_daemon(auri, peer, data, env):
    return subprocess.Popen(
        [auri, 'daemon', 'start', '--foreground', '--data-dir', data, '--s1-desktop-exe', peer],
        cwd=REPO, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
    )


def wait_for_daemon(daemon, auri, data, env):
    started = time.monotonic()
    status = [auri, 'daemon', 'status', '--json', '--data-dir', data]
    while time.monotonic() - started < 6:
        require(daemon.poll() is None, f'prestarted daemon exited {daemon.returncode}')
        try:
            result = subprocess.run(status, cwd=REPO, env=env, timeout=1, capture_output=True)
        except subprocess.TimeoutExpired:
            continue
        if result.returncode == 0:
            return (time.monotonic() - started) * 1000
        time.sleep(0.05)
    raise RuntimeError('prestarted daemon did not become ready')


def exercise(binaries, report, gui, prestart):
    auri, mock, peer, other = binaries
    data = Path(tempfile.gettempdir()).resolve() / f'auriga-s1-{secrets.token_hex(8)}'
    data.mkdir(mode=0o700)
    env = dict(os.environ, AURIGA_S1_PROBE='1', AURIGA_S1_DATA=str(data), AURIGA_S1_AURI=str(auri),
               AURIGA_S1_MOCK_ACP=str(mock), AURIGA_CODEX_ACP_CMD=str(other),
               AURIGA_MOCK_PID_LOG=str(data / 'mock-pids.txt'), RUST_LOG='info')
    # The existing ACP fixture chooses versions and scenarios through these inherited switches.
    for key in tuple(env):
        if key.startswith('AURIGA_MOCK_') and key != 'AURIGA_MOCK_PID_LOG':
            del env[key]
    if sys_platform := os.environ.get('RUNNER_OS'):
        report['runner_os'] = sys_platform
    log = data / 'logs' / 'auriga.log'
    pid_log = data / 'mock-pids.txt'
    attempted = False
    prestarted = None
    try:
        (data / 'workspace').mkdir()
        (data / 'blobs').mkdir()
        with (data / 'blobs' / 's1-sample.bin').open('wb') as sample:
            for index in range(32):
                sample.write(bytes([index]) * (1024 * 1024))
        if gui:
            prepare_webview_blobs(data / 'blobs')
            report['gui_status'] = 'attempted'
        attempted = True
        if prestart:
            prestarted = start_probe_daemon(auri, peer, data, env)
            report['prestart_ready_ms'] = wait_for_daemon(prestarted, auri, data, env)
        try:
            cold = report['cold_peer'] = run_json([peer, 'cold'], env)
        finally:
            report['daemon_startup_stages'] = read_startup_stages(log)
        old_pids = pid_log.read_text(encoding='utf-8').splitlines()
        require(len(old_pids) == 1, 'expected one ACP fixture process before reattachment')
        disconnected = time.perf_counter()
        status = run_json([auri, 'daemon', 'status', '--json', '--data-dir', data], env)
        report['active_sessions_without_peer'] = status['activeSessions']
        env['AURIGA_S1_SESSION'] = cold['task']['session_id']
        warm = report['warm_peer'] = run_json([peer, 'reattach'], env)
        report['between_peer_processes_including_reattachment_ms'] = (time.perf_counter() - disconnected) * 1000
        expected_pid = prestarted.pid if prestarted is not None else cold['spawned_daemon_pid']
        report['same_daemon_pid'] = cold['daemon_pid'] == warm['daemon_pid'] == expected_pid
        report['same_session_generation'] = cold['task']['generation'] == warm['task']['generation']
        report['same_mock_acp_pid'] = old_pids == pid_log.read_text(encoding='utf-8').splitlines()
        report['mock_acp_pid'] = int(old_pids[0])
        require(report['active_sessions_without_peer'] == 1, 'expected an active session between peers')
        require(report['same_daemon_pid'] and warm['spawned_daemon_pid'] is None, 'daemon was replaced on reattachment')
        require(cold['desktop_peer_pid'] != warm['desktop_peer_pid'], 'expected distinct peer processes')
        require(report['same_session_generation'] and report['same_mock_acp_pid'], 'session or ACP process was replaced')
        require(warm['task']['is_running'] and not warm['task']['is_running_after_cancel'],
                'reattached peer did not observe and stop the active run')
        report['warm_attach_within_300ms'] = warm['process_entry_to_welcome_ms'] <= 300
        report['unmanaged_non_desktop'] = run_json([other, 'unmanaged'], env)
        managed = report['managed_peer'] = json.loads((data / 'managed-peer.json').read_text(encoding='utf-8'))
        managed['server_rejected_managed_tree'] = '拒绝受管 Harness 进程树连接' in log.read_text(encoding='utf-8')
        require(managed['server_rejected_managed_tree'], 'daemon did not record a managed-tree rejection')
        codesign_probe(peer, report.setdefault('macos_codesign', {}))
        if gui:
            check_webview(cold['webview'], warm['webview'])
            report['gui_status'] = 'completed'
    finally:
        if attempted:
            try:
                finish_daemon(auri, other, data, env, report)
            finally:
                if prestarted is not None:
                    try:
                        prestarted.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        prestarted.kill()
                        prestarted.wait()
        if not attempted or report.get('daemon_lock_released'):
            cleanup_fixture(data, report)


def read_startup_stages(log):
    if not log.exists():
        return []
    return [{'phase': phase, 'elapsed_us': int(elapsed)} for phase, elapsed in re.findall(
        r'\bs1_startup:\s+phase="([a-z_]+)"\s+elapsed_us=(\d+)', log.read_text(encoding='utf-8'),
    )]


def finish_daemon(auri, other, data, env, report):
    stop = subprocess.run([auri, 'daemon', 'stop', '--data-dir', data], cwd=REPO, env=env,
                          timeout=15, capture_output=True, text=True, errors='replace')
    report['daemon_stop_exit_code'] = stop.returncode
    release = subprocess.run([other, 'wait-stopped'], cwd=REPO, env=env, timeout=8,
                             capture_output=True, text=True, errors='replace')
    report['daemon_lock_released'] = release.returncode == 0


def cleanup_fixture(data, report):
    profile = data / 'webview-profile'
    deadline = time.monotonic() + 8
    while True:
        try:
            shutil.rmtree(data)
            report['fixture_cleanup'] = 'removed'
            return
        except PermissionError as error:
            winerror = getattr(error, 'winerror', None)
            in_profile = error.filename is not None and Path(error.filename).is_relative_to(profile)
            profile_in_use = winerror in (5, 32, 33) and in_profile
            if not profile_in_use and winerror not in (32, 33):
                raise
            if time.monotonic() >= deadline:
                if not profile_in_use:
                    raise
                report['fixture_cleanup'] = 'webview_profile_in_use'
                return
            time.sleep(0.1)


def prepare_webview_blobs(blobs):
    with (blobs / 's1-webview.bin').open('wb') as sample:
        for index in range(8):
            sample.write(bytes([index]) * (1024 * 1024))
    marker = "document.documentElement.setAttribute('data-s1-sample-executed', 'true')"
    (blobs / 's1-active.html').write_text(f'<html><script>{marker}</script></html>', encoding='utf-8')
    (blobs / 's1-active.svg').write_text(
        f'<svg xmlns="http://www.w3.org/2000/svg"><script>{marker}</script></svg>', encoding='utf-8',
    )


def check_webview(cold, warm):
    require(cold['status'] == 'interactive', 'cold page did not become interactive')
    for page in (warm['initial_page'], warm['rebuilt_page']):
        require('error' not in page, f'WebView reported an error: {page.get("error")}')
        require(page['dom_nodes'] == 12_000, 'memory fixture DOM did not render')
        require(len(page['ranges']) == 8, 'WebView did not receive all Blob ranges')
        for index, item in enumerate(page['ranges']):
            start = index * (1024 * 1024)
            end = start + (1024 * 1024) - 1
            require(item['status'] == 206 and item['valid'] and item['content_range'] == f'bytes {start}-{end}/8388608',
                    'WebView received an invalid Blob range')
            require(item['cache_control'] == 'no-store' and item['content_type_options'] == 'nosniff'
                    and item['cross_origin_resource_policy'] == 'same-site', 'WebView missed required Blob response headers')
        require(len(page['active']) == 2 and all(item['status'] == 200 and item['content_type'].startswith('text/plain')
                for item in page['active']), 'SVG or HTML did not return as plain text')
        require(page['stayed_on_local_url'] and not page['script_marker_found'], 'WebView navigated away or executed a sample')
    require(any(url.startswith('https://external.invalid/') for url in warm['blocked_navigations']),
            'native navigation filter did not observe the blocked navigation')
    require(any('case=missing-origin' in item['uri'] and item['origin'] is None and item['status'] == 403
                for item in warm['blob_requests']), 'WebView did not produce a missing-Origin request rejected with 403')


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--report', required=True, type=Path)
    parser.add_argument('--gui', action='store_true')
    parser.add_argument('--prestart-daemon', action='store_true')
    args = parser.parse_args()
    report = {
        'schema_version': 1,
        'platform': platform.system(),
        'os_release': platform.release(),
        'os_version': platform.version(),
        'architecture': platform.machine(),
        'profile': 'release',
        'surface': 'tauri_webview' if args.gui else 'native_owner_channel',
        'daemon_start_mode': 'prestarted' if args.prestart_daemon else 'desktop_autostart',
        'gui_status': 'not_run',
        'status': 'failed',
    }
    try:
        exercise(build(args.gui), report, args.gui, args.prestart_daemon)
        require(report['daemon_stop_exit_code'] == 0 and report['daemon_lock_released'],
                'daemon did not confirm shutdown and release its data lock')
        report['status'] = 'passed'
    except (OSError, ValueError, RuntimeError, subprocess.SubprocessError) as error:
        report['error'] = str(error)
        raise
    finally:
        args.report.parent.mkdir(parents=True, exist_ok=True)
        contents = json.dumps(report, ensure_ascii=True, indent=2) + '\n'
        args.report.write_text(contents, encoding='utf-8')
        print(contents, end='')


if __name__ == '__main__':
    main()
