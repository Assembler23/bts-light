import type { MonitorDeviceInfo } from "../types";

export function gehoertZurHalle(
  geraet: Pick<MonitorDeviceInfo, "online" | "target">,
  felder: { court_id: number }[],
): boolean;
