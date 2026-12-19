import { sshLabel, type SshConfigValid } from "./remoteSettings";
import { workflowSettings } from "./workflowSettings";

/** SSH terminal sessions use the desktop's configurations. */
export async function sshSessionConfigs() {
  return workflowSettings().ssh.configs;
}

export function sshSessionName(config: SshConfigValid) {
  return config.name.trim() || sshLabel(config) || config.id;
}
