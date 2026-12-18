/**
 * The Flutter devices of this window's project and which one launches use. The Run feature
 * shows and changes the selection, Run and Debug read it.
 */
import { create } from "zustand";
import { type FlutterDevice, type FlutterDeviceList, type FlutterEmulator, type RunConfig } from "@/platform/ipc";

interface FlutterDevicesState {
  list: FlutterDeviceList | null;
  /** The device chosen in the toolbar; kept while it is disconnected, so it is used again on return. */
  preferred: string | null;
  root: string | null;
  chooserOpen: boolean;
  /** The emulator started from the chooser, until its device connects. */
  launching: FlutterEmulator | null;
}

export const useFlutterDevices = create<FlutterDevicesState>(() => ({
  list: null,
  preferred: null,
  root: null,
  chooserOpen: false,
  launching: null,
}));

export function usableFlutterDevices(list = useFlutterDevices.getState().list): FlutterDevice[] {
  return list?.devices.filter((d) => !d.unavailable) ?? [];
}

/** The toolbar's device: the chosen one while connected, else the best one connected. */
export function currentFlutterDevice(state = useFlutterDevices.getState()): FlutterDevice | null {
  const usable = usableFlutterDevices(state.list);
  return usable.find((d) => d.id === state.preferred) ?? usable[0] ?? null;
}

const VALUE_OPTIONS = new Set(["-t", "--target", "-d", "--device-id", "--flavor", "--dart-entrypoint-args"]);

/** Keep option values with their flags. A Dart entrypoint argument can itself look like a Flutter flag. */
export function flutterRunOptions(args: readonly string[]) {
  const options: ([string] | [string, string])[] = [];
  for (let i = 0; i < args.length; i++) {
    const arg = args[i]!;
    options.push(VALUE_OPTIONS.has(arg) && i + 1 < args.length ? [arg, args[++i]!] : [arg]);
  }
  return options;
}

/** A `flutter run` command line: its entry point, its device and every other argument. */
export function parseFlutterRun(args: readonly string[]) {
  let entry: string | null = null;
  let device: string | null = null;
  const rest: string[] = [];
  for (const option of flutterRunOptions(args[0] === "run" ? args.slice(1) : args)) {
    const [arg, value] = option;
    if (arg === "-t" || arg === "--target") entry = value || null;
    else if (arg.startsWith("--target=")) entry = arg.slice("--target=".length) || null;
    else if (arg === "-d" || arg === "--device-id") device = value || null;
    else if (arg.startsWith("--device-id=")) device = arg.slice("--device-id=".length) || null;
    else rest.push(...option);
  }
  return { entry, device, rest };
}

/** The device `rc` itself names, which wins over the toolbar. */
export function pinnedFlutterDevice(rc: RunConfig): string | null {
  const param = rc.params?.device?.trim();
  if (param) return param;
  return rc.kind === "flutter" ? parseFlutterRun(rc.args).device : null;
}

/** The `-d` value for launching `rc`; null leaves the choice to `flutter`. */
export function flutterDeviceFor(rc: RunConfig): string | null {
  return pinnedFlutterDevice(rc) ?? currentFlutterDevice()?.id ?? null;
}

/**
 * Which device a run of `rc` occupies; null for anything but a Flutter run. Two runs of one
 * configuration on different devices are not the same instance, so they run side by side.
 */
export function flutterInstanceKey(rc: RunConfig): string | null {
  return rc.kind === "flutter" ? flutterDeviceFor(rc) : null;
}

/** `a` and `b` would be the same instance of one configuration: one id, and for Flutter one device. */
export function sameRunInstance(a: RunConfig, b: RunConfig): boolean {
  return a.id === b.id && flutterInstanceKey(a) === flutterInstanceKey(b);
}
