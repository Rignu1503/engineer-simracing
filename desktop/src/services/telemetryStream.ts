import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { EngineerStateSnapshot } from "../types/engineer";
import { engineerApi } from "./api";

type SnapshotHandler = (snapshot: EngineerStateSnapshot) => void;
type StatusHandler = (isConnected: boolean) => void;

export function connectEngineerEventStream(
  onSnapshot: SnapshotHandler,
  onStatus: StatusHandler,
): () => void {
  let isDisposed = false;
  let unlisten: UnlistenFn | null = null;

  engineerApi
    .getState()
    .then((initial) => {
      if (isDisposed) return;
      onStatus(true);
      onSnapshot(initial);
    })
    .catch(() => {
      if (!isDisposed) onStatus(false);
    });

  listen<EngineerStateSnapshot>("engineer:snapshot", (event) => {
    if (isDisposed) return;
    onStatus(true);
    onSnapshot(event.payload);
  })
    .then((fn) => {
      if (isDisposed) {
        fn();
      } else {
        unlisten = fn;
      }
    })
    .catch(() => {
      if (!isDisposed) onStatus(false);
    });

  return () => {
    isDisposed = true;
    if (unlisten) {
      unlisten();
      unlisten = null;
    }
  };
}
