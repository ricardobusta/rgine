#!/usr/bin/env python3
"""Open the desktop build manager or query its catalog from the command line."""
import argparse
import json
from pathlib import Path
import queue
import subprocess
import sys
from threading import Thread
import webbrowser

import build_manager as manager


def desktop(cli, project, allow_override):
    import tkinter as tk
    from tkinter import filedialog, ttk

    try:
        root = tk.Tk()
    except tk.TclError as error:
        raise ValueError(f"Could not open the build manager window: {error}") from error
    root.title("Rgine Build Manager")
    root.geometry("940x650")
    root.minsize(720, 560)
    root.configure(background="#101820")
    style = ttk.Style(root)
    style.theme_use("clam")
    style.configure(".", font=("TkDefaultFont", 11), background="#101820", foreground="#e6edf2")
    style.configure("TFrame", background="#101820")
    style.configure("Title.TLabel", font=("TkDefaultFont", 20, "bold"))
    style.configure("Muted.TLabel", foreground="#9cb1bf")
    style.configure("TLabelframe", bordercolor="#304552")
    style.configure("TButton", background="#263b48", padding=(10, 6))
    style.configure("Primary.TButton", background="#176653", foreground="#f4fffb")
    style.map("TButton", background=[("active", "#365467")],
              foreground=[("disabled", "#8094a1")])
    style.map("Primary.TButton", background=[("active", "#208068")])
    style.configure("TCombobox", fieldbackground="#263b48", arrowcolor="#e6edf2")
    style.map("TCombobox", fieldbackground=[("readonly", "#263b48")],
              foreground=[("readonly", "#e6edf2")])
    style.configure("Treeview", background="#16232d", fieldbackground="#16232d", rowheight=30,
                    borderwidth=0)
    style.configure("Treeview.Heading", background="#263b48", padding=5)
    style.map("Treeview", background=[("selected", "#176653")],
              foreground=[("selected", "#f4fffb")])

    outer = ttk.Frame(root, padding=22)
    outer.pack(fill="both", expand=True)
    ttk.Label(outer, text="Build Manager", style="Title.TLabel").pack(anchor="w")
    project_bar = ttk.Frame(outer, padding=(0, 9, 0, 12))
    project_bar.pack(fill="x")
    project_label = tk.StringVar(value="Open an Rgine project folder")
    ttk.Label(project_bar, textvariable=project_label, style="Muted.TLabel").pack(side="left", fill="x", expand=True)
    open_button = ttk.Button(project_bar, text="Open Project…")
    open_button.pack(side="right", padx=(8, 0))
    refresh_button = ttk.Button(project_bar, text="Refresh")
    refresh_button.pack(side="right")

    settings = ttk.LabelFrame(outer, text="New build", padding=12)
    settings.pack(fill="x", pady=(0, 14))
    form = ttk.Frame(settings)
    form.pack(fill="x")
    for column, title in enumerate(("Profile", "Target", "Mode")):
        ttk.Label(form, text=title, style="Muted.TLabel").grid(row=0, column=column, sticky="w", padx=(0, 12))
    profile_value = tk.StringVar(value="Custom build")
    target_value = tk.StringVar()
    mode_value = tk.StringVar(value="development")
    profiles = ttk.Combobox(form, textvariable=profile_value, state="readonly", width=24)
    targets = ttk.Combobox(form, textvariable=target_value, state="readonly", width=22)
    modes = ttk.Combobox(form, textvariable=mode_value, values=("development", "release"),
                         state="readonly", width=15)
    for column, field in enumerate((profiles, targets, modes)):
        field.grid(row=1, column=column, sticky="ew", padx=(0, 12), pady=(4, 8))
        form.columnconfigure(column, weight=1)
    build_button = ttk.Button(form, text="Build", style="Primary.TButton")
    build_button.grid(row=1, column=3, pady=(4, 8))
    strip = ttk.Frame(settings)
    strip.pack(fill="x")
    harden_value = tk.BooleanVar()
    encrypt_value = tk.BooleanVar()
    inspector_value = tk.BooleanVar()
    override_value = tk.BooleanVar(value=allow_override)
    harden = ttk.Checkbutton(strip, text="Compact scripts", variable=harden_value)
    encrypt = ttk.Checkbutton(strip, text="Encrypt media", variable=encrypt_value)
    inspector = ttk.Checkbutton(strip, text="Scene inspector", variable=inspector_value)
    override = ttk.Checkbutton(strip, text="Allow engine override",
                              variable=override_value)
    for button in (harden, encrypt, inspector, override):
        button.pack(side="left", padx=(0, 14))
    protection_value = tk.StringVar()
    ttk.Label(settings, textvariable=protection_value, style="Muted.TLabel", wraplength=680).pack(anchor="w")

    ttk.Label(outer, text="Builds", font=("TkDefaultFont", 13, "bold")).pack(anchor="w", pady=(0, 5))
    listing = ttk.Frame(outer)
    listing.pack(fill="both", expand=True)
    columns = ("target", "profile", "mode", "revision")
    tree = ttk.Treeview(listing, columns=columns, show="headings", selectmode="browse", height=7)
    for key, title, width in zip(columns, ("Target", "Profile", "Mode", "Source"), (130, 180, 100, 165)):
        tree.heading(key, text=title)
        tree.column(key, width=width, minwidth=90)
    scroll = ttk.Scrollbar(listing, command=tree.yview, orient="vertical")
    tree.configure(yscrollcommand=scroll.set)
    tree.pack(side="left", fill="both", expand=True)
    scroll.pack(side="right", fill="y")
    run_bar = ttk.Frame(outer, padding=(0, 8, 0, 6))
    run_bar.pack(fill="x")
    detail = tk.StringVar()
    ttk.Label(run_bar, textvariable=detail, style="Muted.TLabel", wraplength=610).pack(side="left")
    run_button = ttk.Button(run_bar, text="Run Build")
    run_button.pack(side="right")
    status = tk.StringVar()
    ttk.Label(outer, textvariable=status, style="Muted.TLabel", wraplength=820).pack(anchor="w")

    model = {"profiles": {}, "artifacts": []}
    builds = {}
    results = queue.Queue()
    servers = {}
    running = False
    target_for_label = {label: key for key, label in manager.TARGET_LABELS.items()}
    custom_mode = "development"
    initial_project, project = project, None

    def selected():
        item = tree.selection()
        return builds.get(item[0]) if item else None

    def update_run(*_):
        artifact = selected()
        run_button.configure(state="normal" if artifact and artifact["compatible"] and not running else "disabled")
        if artifact:
            notes = [artifact["id"]]
            if artifact["inspector"]:
                notes.append("Scene inspector")
            if artifact["reason"]:
                notes.append(artifact["reason"])
            detail.set(" · ".join(notes))
        else:
            detail.set("Select a build to see its path.")

    def update_options(reset_target=False):
        nonlocal custom_mode
        profile = model["profiles"].get(profile_value.get())
        pending = set(model.get("pendingExportTargets", ()))
        target_ids = (profile["targets"] if profile else
                      [key for key in manager.TARGET_LABELS
                       if key not in pending and (key != "ios" or sys.platform == "darwin")])
        labels = [manager.TARGET_LABELS[key] for key in target_ids]
        if profile:
            labels.insert(0, "All targets")
        targets.configure(values=labels)
        if reset_target or target_value.get() not in labels:
            target_value.set(labels[0])
        if profile:
            mode_value.set(profile["mode"])
        elif reset_target:
            mode_value.set(custom_mode)
        else:
            custom_mode = mode_value.get()
        target = target_for_label.get(target_value.get())
        pending_selection = pending.intersection([target] if target else target_ids)
        includes_ios = target == "ios" or target is None and "ios" in target_ids
        ios_problem = ""
        if includes_ios:
            if sys.platform != "darwin":
                ios_problem = "iOS Simulator packaging requires macOS with Xcode."
            elif mode_value.get() != "development":
                ios_problem = "iOS Simulator packaging requires development mode."
        web = target in {"web-static", "itch-html5-zip"}
        for widget in (profiles, targets):
            widget.configure(state="disabled" if running else "readonly")
        modes.configure(state="disabled" if running or profile else "readonly")
        for widget in (harden, encrypt):
            widget.configure(state="normal" if web and not profile and not running else "disabled")
        debug = web and not profile and mode_value.get() == "development"
        inspector.configure(state="normal" if debug and not running else "disabled")
        override.configure(state="normal" if mode_value.get() == "development" and not running else "disabled")
        if profile:
            options = profile.get("options", {}).get(target, {})
            harden_value.set(options.get("harden", False))
            encrypt_value.set(options.get("encrypt_assets", False))
            inspector_value.set(options.get("inspector", False))
            flagged = [ios_problem] if ios_problem else []
            for key in target_ids:
                if target and key != target:
                    continue
                flags = profile.get("options", {}).get(key, {})
                active = [label for field, label in (("harden", "compact scripts"),
                          ("encrypt_assets", "encrypted media"), ("inspector", "scene inspector"),
                          ("version_label", "version label")) if flags.get(field)]
                if active:
                    flagged.append(f"{manager.TARGET_LABELS[key]} · {', '.join(active)}")
            if pending_selection:
                names = ", ".join(manager.TARGET_LABELS[key] for key in target_ids if key in pending_selection)
                flagged.append(f"Packaging pending for {names}.")
            protection_value.set("   ".join(flagged))
        else:
            protection_value.set(ios_problem)
            if not web or reset_target:
                harden_value.set(False)
                encrypt_value.set(False)
            if not debug or reset_target:
                inspector_value.set(False)
        build_button.configure(state="normal" if project and not running and not pending_selection and not ios_problem else "disabled")
        refresh_button.configure(state="normal" if project and not running else "disabled")
        open_button.configure(state="disabled" if running else "normal")
        update_run()

    def set_catalog(result):
        nonlocal model
        had_profiles = bool(model["profiles"])
        model = result
        choices = list(model["profiles"]) + ["Custom build"]
        profiles.configure(values=choices)
        reset = profile_value.get() not in choices or (
            profile_value.get() == "Custom build" and not had_profiles and len(choices) > 1)
        if reset:
            profile_value.set(choices[0])
        prior = tree.selection()
        tree.delete(*tree.get_children())
        builds.clear()
        for artifact in model["artifacts"]:
            item = artifact["id"]
            source = "Current" if artifact["current"] else f"Earlier · {artifact['revision'][:8]}"
            tree.insert("", "end", iid=item, values=(manager.TARGET_LABELS[artifact["target"]],
                        artifact["profile"] or "Custom", artifact["mode"], source))
            builds[item] = artifact
        if prior and prior[0] in builds:
            tree.selection_set(prior[0])
        elif builds:
            tree.selection_set(next(iter(builds)))
        update_options(reset)

    def poll():
        nonlocal running
        try:
            callback, value, error = results.get_nowait()
        except queue.Empty:
            root.after(60, poll)
            return
        running = False
        if error:
            status.set(str(error))
        else:
            callback(value)
        update_options()
        root.after(60, poll)

    def submit(message, work, done):
        nonlocal running
        if running:
            return
        running = True
        status.set(message)
        update_options()

        def worker():
            try:
                results.put((done, work(), None))
            except (ValueError, OSError, subprocess.SubprocessError) as error:
                results.put((done, None, error))
        Thread(target=worker, daemon=True).start()

    def refresh(candidate=None):
        selected_project = candidate or project
        if not selected_project:
            return
        allow = override_value.get()

        def refreshed(result):
            nonlocal project
            project = selected_project
            project_label.set(str(selected_project))
            set_catalog(result)
            status.set(f"{len(result['artifacts'])} builds" if result["artifacts"] else "No builds found.")

        submit("Reading project and builds…", lambda: manager.catalog(cli, selected_project, allow), refreshed)

    def open_project():
        folder = filedialog.askdirectory(parent=root, title="Open an Rgine project")
        if folder:
            refresh(Path(folder).resolve())

    def build():
        name = profile_value.get()
        profile = name if name in model["profiles"] else None
        target = target_for_label.get(target_value.get())
        mode = mode_value.get()
        allow = override_value.get() and mode == "development"
        args = (cli, project, profile, target, mode, harden_value.get(), encrypt_value.get(),
                allow, inspector_value.get())

        def complete(result):
            set_catalog(result)
            status.set("Build published.")

        def work():
            manager.build_project(*args)
            return manager.catalog(cli, args[1], allow)

        submit("Building…", work, complete)

    def run_build(*_):
        artifact = selected()
        if running or not artifact or not artifact["compatible"]:
            return

        def launch():
            if artifact["entrypoint"]:
                manager.launch_native(artifact)
                return "Native build launched."
            path = artifact["path"]
            if path not in servers:
                server, url = manager.web_server(artifact)
                Thread(target=server.serve_forever, daemon=True).start()
                servers[path] = server, url
            _, url = servers[path]
            webbrowser.open(url)
            return url

        def launched(message):
            status.set(message)

        submit("Launching build…", launch, launched)

    def close():
        if running:
            status.set("Wait for the current operation to finish before closing.")
            return
        for server, _ in servers.values():
            server.shutdown()
            server.server_close()
        root.destroy()

    profiles.bind("<<ComboboxSelected>>", lambda _: update_options(True))
    targets.bind("<<ComboboxSelected>>", lambda _: update_options())
    modes.bind("<<ComboboxSelected>>", lambda _: update_options())
    tree.bind("<<TreeviewSelect>>", update_run)
    tree.bind("<Double-1>", run_build)
    run_button.configure(command=run_build)
    build_button.configure(command=build)
    refresh_button.configure(command=refresh)
    open_button.configure(command=open_project)
    root.protocol("WM_DELETE_WINDOW", close)
    set_catalog(model)
    root.after(60, poll)
    if initial_project:
        root.after_idle(lambda: refresh(initial_project))
    root.mainloop()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("project", nargs="?", type=Path)
    parser.add_argument("--cli", type=Path, default=manager.default_cli())
    parser.add_argument("--allow-engine-override", action="store_true")
    actions = parser.add_mutually_exclusive_group()
    actions.add_argument("--list", action="store_true", help="Print profiles and local builds as JSON")
    actions.add_argument("--serve", metavar="BUILD", help="Serve a cataloged web build over loopback HTTP")
    args = parser.parse_args()
    cli = args.cli.resolve()
    project = args.project.resolve() if args.project else None
    if not cli.is_file():
        parser.error("Rgine CLI is missing. Run tools/cargo build --locked -p rgine or pass --cli.")
    if args.list or args.serve:
        if project is None:
            parser.error("a project path is required")
        report = manager.catalog(cli, project, args.allow_engine_override)
        if args.list:
            print(json.dumps(report, indent=2))
            return
        artifact = next((item for item in report["artifacts"] if item["id"] == args.serve), None)
        if not artifact:
            raise ValueError(f"unknown build {args.serve}")
        server, url = manager.web_server(artifact)
        with server:
            print(json.dumps({"url": url}), flush=True)
            server.serve_forever()
    else:
        desktop(cli, project, args.allow_engine_override)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, ImportError) as error:
        sys.exit(str(error))
    except KeyboardInterrupt:
        pass
