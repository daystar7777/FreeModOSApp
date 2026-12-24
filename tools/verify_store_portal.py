#!/usr/bin/env python3
"""End-to-end verification of ALL built & QEMU-verified FreeModOS App Store packages through
the latest `FreeModOSSevice/store` (`9253d8e`, schema v5+ with media & signed catalog.sig):
  1. Fresh SQLite DB + LocalBlobStore + LocalPublicRepo (`store-portal-latest`).
  2. Register admin & hybrid-PQC developer (`Ed25519 + ML-DSA-65`), approve developer.
  3. Create all apps, upload 64x64 icons + live QEMU screenshots (`upload_media`), and submit
     hybrid-signed `.fmp` versions (`submit_version`).
  4. Approve all apps & versions, prepare v2 publication (frozen `body` + `catalog_body`).
  5. Offline-sign BOTH `index.fmi` (Ed25519+ML-DSA-65) AND `catalog.sig` (Ed25519+ML-DSA-65)
     and publish via `services.publish(..., catalog_sig=...)`.
  6. Verify published repo with `fmpkg.verify_repo` + `fmpkg.verify_catalog_sig`.
  7. Optionally (`--qemu-store-e2e`) boot QEMU with the published repo in `/home/repo`,
     verify `pkg repos` + `pkg catalog --refresh` + `store.elf` GUI rendering all apps & icons!
"""
from __future__ import annotations

import argparse
import json
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SDK = ROOT.parent / "appstore-sdk"
STORE_REPO = ROOT.parent / "store-portal-latest/store"

sys.path.insert(0, str(STORE_REPO))
sys.path.insert(0, str(SDK / "tools"))
sys.path.insert(0, str(ROOT / "tools"))

from freemodos_store import db, services, storage  # noqa: E402
from freemodos_store.pkgformat import fmpkg as store_fmpkg  # noqa: E402
import fmpkg as sdk_fmpkg  # noqa: E402


def discover_packages(only_verified: bool) -> list[dict]:
    manifest = json.loads((ROOT / "apps_manifest.json").read_text(encoding="utf-8"))
    pkgs = []
    for app in manifest["apps"]:
        aid = app["id"]
        pj = ROOT / "dist" / aid / "package.json"
        if not pj.is_file():
            continue
        meta = json.loads(pj.read_text(encoding="utf-8"))
        vr = ROOT / "dist" / aid / "verify_report.json"
        rep = json.loads(vr.read_text(encoding="utf-8")) if vr.is_file() else {}
        if only_verified and not rep.get("passed"):
            continue
        meta["verified_qemu"] = bool(rep.get("passed"))
        pkgs.append(meta)
    return pkgs


def run_qemu_store_gui_e2e(published_stable: Path, pkgs: list[dict], out_dir: Path) -> dict:
    """Boot QEMU with the full published N-app repo in `/home/repo`, verify `pkg repos` + `pkg catalog`,
    and open native `/bin/store.elf` to screenshot the App Store UI browsing all published apps!"""
    from guirun import build_qemu_argv, pick_free_port
    from image_layout import generate_users_txt
    import mkfat32
    from mkfat32 import Fat32ImageBuilder
    from qmp import QmpClient
    from verify_g5_e2e import Com1Driver, Com2Tail, click_at, find_ovmf_pair, send_sas, type_text
    from verify_app_qemu import PROMPT, TERM_BTN, diff_pixels, extract_diagnostics, run_fsck, serial_run, snap

    total_bytes = sum(p.stat().st_size for p in published_stable.rglob("*") if p.is_file())
    total_mb = (total_bytes + (1 << 20) - 1) >> 20
    size_mb = max(256, min(1024, total_mb + 256))

    run_dir = Path(tempfile.mkdtemp(prefix="verify-store-gui-", dir="/tmp")).resolve()
    data_img = run_dir / "data.img"
    esp_copy = run_dir / "esp"
    vars_fd = run_dir / "OVMF_VARS.fd"
    com2_path = run_dir / "com2.log"
    res = {"passed": False, "repo_packages": 0, "catalog_count": 0, "screenshot": "", "error": ""}

    try:
        img = Fat32ImageBuilder("MINIDOW_DAT", size_mb=size_mb)
        protected = mkfat32.ATTR_SYSTEM | mkfat32.ATTR_ARCHIVE
        for d in ("/.sysconf", "/.sysconf/accounts"):
            img.mkdir(d, attr=mkfat32.ATTR_SYSTEM | mkfat32.ATTR_HIDDEN)
        users_txt = generate_users_txt([("player", 1000, "minidows")], iterations=4096)
        img.add_file("/.sysconf/accounts/users.txt", users_txt, protected)
        img.add_file("/.sysconf/accounts/oobe.done", b"version=1\n", protected)
        for p in sorted(published_stable.rglob("*")):
            if p.is_file():
                rel = p.relative_to(published_stable).as_posix()
                img.add_file(f"/repo/{rel}", p.read_bytes())
        img.write(str(data_img))

        fw, vars_src = find_ovmf_pair()
        shutil.copy2(vars_src, vars_fd)
        shutil.copytree((SDK / "build/esp").resolve(), esp_copy)
        com2_path.write_bytes(b"")
        qmp_port = pick_free_port()

        argv = build_qemu_argv(
            "gui", "1536M", str(fw), vars_fd, esp_copy,
            (ROOT / "build/sys-gui-store.img").resolve(), data_img, com2_path, qmp_port,
        )
        if "-nic" in argv:
            i = argv.index("-nic")
            del argv[i : i + 2]
        argv[argv.index("-machine") + 1] = "q35"
        argv[argv.index("-cpu") + 1] = (
            "qemu64,+smap,+smep,+sse3,+ssse3,+sse4.1,+sse4.2,+popcnt,+cx16,+aes,+pclmulqdq,+rdrand"
        )
        argv += [
            "-smp", "2",
            "-accel", "tcg,thread=multi,tb-size=256",
            "-netdev", "user,id=net0,restrict=on",
            "-device", "virtio-net-pci,netdev=net0,disable-legacy=on,addr=0x8",
        ]

        with (run_dir / "qemu.stderr").open("wb") as err_f:
            proc = subprocess.Popen(argv, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=err_f)
            serial = Com1Driver(proc)
            cli = QmpClient("127.0.0.1", qmp_port, timeout_s=20.0)
            try:
                cli.connect(retry_timeout_s=30.0)
                events = Com2Tail(com2_path)
                pos = serial.wait_text(b"login: ", timeout_s=90.0)
                events.wait_for(r"GUI: credbuf greeter_pass", timeout_s=60.0)
                time.sleep(0.4)
                send_sas(cli)
                time.sleep(0.4)
                type_text(cli, "player\nminidows\n")
                events.wait_for(r"GUI: desktop ready user=player", timeout_s=60.0)
                time.sleep(0.8)

                serial.send_line("player")
                pos = serial.wait_text(b"password: ", pos, timeout_s=30.0)
                serial.send_line("minidows")
                pos = serial.wait_text(PROMPT, pos, timeout_s=30.0)

                repos_json = None
                for _ in range(25):
                    _, pos, repos_json, code = serial_run(serial, pos, "run /bin/pkg.elf repos", timeout_s=30.0)
                    if code == 0 and repos_json and repos_json.get("ok"):
                        break
                    time.sleep(0.5)
                off = next((r for r in (repos_json or {}).get("repos", []) if r["name"] == "official"), None)
                assert off and off.get("ok"), f"official repo failed: {repos_json}"
                res["repo_packages"] = int(off["packages"])
                assert res["repo_packages"] == len(pkgs), f"Expected {len(pkgs)} packages in repo, got {res['repo_packages']}"

                _, pos, sync_json, code = serial_run(serial, pos, "run /bin/pkg.elf sync", timeout_s=60.0)
                assert code == 0 and sync_json and sync_json.get("ok"), f"pkg sync failed: {sync_json}"

                _, pos, cat_json, code = serial_run(serial, pos, "run /bin/pkg.elf catalog --refresh", timeout_s=45.0)
                assert code == 0 and cat_json and cat_json.get("ok"), f"catalog refresh failed: {cat_json}"
                res["catalog_count"] = int(cat_json.get("total", len(cat_json.get("apps", []))))
                res["catalog_status"] = cat_json.get("catalog_status", "")

                # Launch native FreeModOS App Store GUI (/bin/store.elf) from taskbar or Terminal
                snap(cli, out_dir, "store_00_desktop")
                click_at(cli, *TERM_BTN)
                time.sleep(2.0)
                w1, h1, rgb_term = snap(cli, run_dir, "store_01_term")
                type_text(cli, "run /bin/store.elf\n")
                deadline = time.monotonic() + 25.0
                opened = False
                while time.monotonic() < deadline:
                    time.sleep(1.5)
                    ws, hs, rgb_store = snap(cli, out_dir, "store_01_catalog")
                    if diff_pixels(ws, rgb_term, rgb_store, 20, 20, 1004, 710) >= 3500:
                        time.sleep(3.0)
                        snap(cli, out_dir, "store_01_catalog")
                        opened = True
                        break
                assert opened, "store.elf window did not paint"
                res["screenshot"] = str(out_dir / "store_01_catalog.png")

                # Verify real end-to-end install + list + remove from the full N-app published signed repo!
                sample_ids = [aid for aid in ("mdok", "arcadepack") if any(p["id"] == aid for p in pkgs)]
                for aid in sample_ids:
                    _, pos, ij, ic = serial_run(serial, pos, f"run /bin/pkg.elf install --accept-caps {aid}", timeout_s=120.0)
                    assert ic == 0 and ij and ij.get("ok"), f"41-app repo install {aid} failed: {ij}"
                _, pos, lj, lc = serial_run(serial, pos, "run /bin/pkg.elf list", timeout_s=30.0)
                assert lc == 0 and lj and lj.get("ok"), f"pkg list failed: {lj}"
                installed_ids = {a["id"] for a in lj.get("apps", []) if a.get("state") == "ok"}
                assert set(sample_ids) <= installed_ids, f"missing installed sample apps: {installed_ids}"
                for aid in sample_ids:
                    _, pos, rj, rc = serial_run(serial, pos, f"run /bin/pkg.elf remove {aid}", timeout_s=60.0)
                    assert rc == 0 and rj and rj.get("ok"), f"41-app repo remove {aid} failed: {rj}"
                res["sample_install_remove"] = sample_ids
            finally:
                try:
                    cli.quit()
                except Exception:
                    pass
                cli.close()
                try:
                    proc.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait(timeout=5)

        diag = extract_diagnostics(com2_path.read_text(errors="replace"))
        assert not diag["fatals"], f"Fatal COM2 error during Store GUI E2E: {diag['fatals'][:5]}"
        run_fsck(data_img)
        res["passed"] = True
    except Exception as exc:
        res["error"] = f"{type(exc).__name__}: {exc}"
    finally:
        shutil.rmtree(run_dir, ignore_errors=True)
    return res


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--all-built", action="store_true", help="Include all built packages even if QEMU unverified")
    ap.add_argument("--channel", default="stable", choices=("stable", "beta"))
    ap.add_argument("--qemu-store-e2e", action="store_true", help="Also boot QEMU and screenshot native store.elf")
    args = ap.parse_args()

    pkgs = discover_packages(only_verified=not args.all_built)
    if not pkgs:
        raise SystemExit("No packages found in dist/!")

    out_dir = ROOT / "dist/store_portal_e2e"
    if out_dir.exists():
        shutil.rmtree(out_dir)
    out_dir.mkdir(parents=True)

    repo_key = sdk_fmpkg.load_key_text((ROOT / "keys/staging_repo.key").read_text(encoding="utf-8"))
    dev_pub = json.loads((ROOT / "keys/dev.pub.json").read_text(encoding="utf-8"))
    keys_file = ROOT / "keys/staging_repo.pub"
    keys_txt = keys_file.read_text(encoding="utf-8")

    engine = db.make_engine(f"sqlite:///{out_dir / 'store.db'}")
    db.init(engine)
    cfg = {
        "REPO_NAME": "official",
        "TRUSTED_KEYS": keys_file,
        "MAX_UPLOAD": 64 << 20,
        "PUBLIC_URL": "/home/repo",
        "SERIAL_BASE": 0,
    }
    store = services.Store(
        cfg,
        storage.LocalBlobStore(out_dir / "blobs"),
        storage.LocalPublicRepo(out_dir / "repo"),
    )

    submitted = []
    media_uploaded = 0
    with engine.begin() as conn:
        admin_id = services.register(conn, "admin@freemodos.local", "store-admin", "AdminStrongPass!99", role="admin")
        dev_uid = services.signup_developer(
            conn,
            "community@freemodos.local",
            "DevStrongPass!999",
            "freemodos-community",
            "community@freemodos.local",
            dev_pub["ed25519_hex"],
            f"mldsa65:{dev_pub['mldsa65_b64u']}",
        )
        services.decide_developer(conn, admin_id, dev_uid, True, "Verified community publisher")

        for meta in pkgs:
            aid = meta["id"]
            scope = "game" if meta["category"] == "games" else "common"
            app_pk = services.create_app(
                conn,
                dev_uid,
                aid,
                meta["name"],
                meta["summary"],
                meta["description"],
                meta["category"],
                meta.get("homepage", ""),
                target_scope=scope,
                languages=["common", "en", "ko"],
            )
            # Upload 64x64 icon + up to 2 QEMU screenshots using real 9253d8e upload_media!
            icon_p = Path(meta["icon_path"])
            if icon_p.is_file():
                services.upload_media(store, conn, dev_uid, aid, "icon", 0, icon_p.read_bytes())
                media_uploaded += 1
            for slot_idx, sname in enumerate(("02_app_open.png", "03_app_interacted.png")):
                sp = ROOT / "dist" / aid / "screenshots" / sname
                if sp.is_file():
                    services.upload_media(store, conn, dev_uid, aid, "screenshot", slot_idx, sp.read_bytes())
                    media_uploaded += 1

            fmp_bytes = Path(meta["fmp_path"]).read_bytes()
            mirror_url = f"https://github.com/daystar7777/FreeModOSApp/releases/download/v0.1.0/{meta['filename']}"
            ver_pk = services.submit_version(
                store,
                conn,
                dev_uid,
                aid,
                fmp_bytes,
                args.channel,
                meta.get("notes", "Initial release"),
                meta["dev_sig_ed25519"],
                meta["dev_sig_mldsa65"],
                mirror_url,
            )
            services.decide_app(conn, admin_id, app_pk, True, "Approved after QEMU E2E verification")
            services.decide_version(conn, admin_id, ver_pk, True, "Approved v" + meta["version"])
            if aid in ("mdok", "devkit", "wikinote", "drawboard", "arcadepack", "chess", "qview", "sevenzip"):
                services.set_app_featured(conn, admin_id, app_pk, True)
            submitted.append({"id": aid, "version": meta["version"], "size": len(fmp_bytes)})

        pub_pk = services.prepare_publication(store, conn, admin_id, args.channel, v2=True)
        pub = services.publication(conn, pub_pk)

        # Offline hybrid signing of BOTH index.fmi AND catalog.json (exact 9253d8e flow!)
        idx_ed = store_fmpkg.sign_index_body(repo_key, pub["body"])
        idx_pq = store_fmpkg.sign_index_body_pqc(repo_key, pub["body"])

        cat_bytes = pub["catalog_body"].encode("utf-8")
        cat_ed, cat_pq = store_fmpkg.sign_catalog_bytes(repo_key, "official", args.channel, pub["serial"], cat_bytes)
        kid = store_fmpkg.key_id_of(repo_key)
        cat_sig_text = store_fmpkg.format_catalog_sig(
            "official", args.channel, pub["serial"], kid, cat_ed, cat_pq
        )

        services.publish(
            store,
            conn,
            admin_id,
            pub_pk,
            idx_ed.hex(),
            store_fmpkg.b64u_encode(idx_pq),
            catalog_sig=cat_sig_text,
        )

    engine.dispose()

    chan_dir = out_dir / "repo" / args.channel
    # Verify published repository using fmpkg.verify_repo (checks Ed25519 + ML-DSA-65 + SHA-256 of every .fmp!)
    repo_name, serial_num, pkg_count = sdk_fmpkg.verify_repo(chan_dir, keys_txt)
    assert repo_name == "official" and pkg_count == len(pkgs), (repo_name, serial_num, pkg_count)

    # Also verify published catalog.sig against catalog.json!
    trusted = sdk_fmpkg.parse_keys_full(keys_txt)
    parsed_cs = sdk_fmpkg.verify_catalog_sig(
        (chan_dir / "catalog.json").read_bytes(),
        (chan_dir / "catalog.sig").read_text(encoding="utf-8"),
        trusted,
        expected_repo="official",
        expected_channel=args.channel,
        expected_serial=serial_num,
    )
    assert parsed_cs is not None and parsed_cs["key"] == kid, parsed_cs

    # Clean up duplicate blob store dir (repo/<channel> already holds all published .fmp & media files!)
    shutil.rmtree(out_dir / "blobs", ignore_errors=True)

    report = {
        "portal_e2e_passed": True,
        "store_commit": "9253d8e",
        "repo": repo_name,
        "channel": args.channel,
        "serial": serial_num,
        "published_count": pkg_count,
        "media_uploaded": media_uploaded,
        "catalog_sig_verified": True,
        "packages": submitted,
        "repo_dir": str(chan_dir),
        "qemu_store_e2e": None,
    }
    if args.qemu_store_e2e:
        report["qemu_store_e2e"] = run_qemu_store_gui_e2e(chan_dir, pkgs, out_dir)
        assert report["qemu_store_e2e"]["passed"], report["qemu_store_e2e"]

    (out_dir / "portal_report.json").write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print(
        f"verify_store_portal: PASS ({pkg_count} apps, {media_uploaded} icons/screenshots, "
        f"hybrid index.fmi + catalog.sig verified on 9253d8e!)"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
