/**
 * SSH: credential prompts of `ssh` / `git` child processes (askpass) and
 * Tools › Start SSH Session. The configurations live in Settings › Tools ›
 * SSH Configurations.
 */
import { executeAction, registerActions } from "@/platform/actions";
import { useAskpass } from "./askpass";
import { activateAskpassPrompts } from "./askpassPrompts";
import { startPasswordMigrationNotice } from "./passwordMigration";
import { chooseSshSession, SSH_SETTINGS_PAGE, startSshSession } from "./session";

export function activate(): () => void {
  const disposers = [
    startPasswordMigrationNotice(),
    activateAskpassPrompts(),
    registerActions([
      {
        id: "ssh.startSession",
        title: "Start SSH Session…",
        description: "Opens a terminal tab connected to an SSH configuration (`arg`: its id; otherwise a chooser).",
        category: "Tools",
        icon: "terminal",
        when: "projectOpen",
        keywords: ["ssh", "remote", "terminal", "shell", "connect"],
        run: ({ arg }) => (typeof arg === "string" && arg ? startSshSession(arg) : chooseSshSession()),
      },
      {
        id: "ssh.configurations",
        title: "SSH Configurations…",
        category: "Tools",
        icon: "settings",
        keywords: ["ssh", "remote", "host"],
        run: () => void executeAction("file.settings", SSH_SETTINGS_PAGE),
      },
    ]),
  ];
  return () => {
    disposers.reverse().forEach((d) => d());
    useAskpass.setState({ queue: [] });
  };
}
