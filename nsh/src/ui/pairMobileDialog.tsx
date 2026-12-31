/**
 * Pair Mobile Device, from the reference's `mobile-pairing/PairDialog.tsx`:
 * a dialog titled `Pair Mobile Device with This Computer` with its device list
 * under `Paired Devices`.
 *
 * The web backend has no `mobile_pair` or `mobile_devices`, so both fail with
 * `command … is not available` and the dialog shows that, as the reference does
 * over the same backend.
 */
import { computed, signal, Text, View, Scroll } from "nsh";
import { Button, Dialog } from "nsh/base";
import { call, invoke, type IdeError } from "../platform/ipc";
import { centreMargin } from "./dialogPlacement";
import { bindDialogEscape } from "./dialogEscape";

type MobileDevice = { id: string; name: string };

const open = signal(false);
// Escape: the default keymap binds the key to `toolwindow.focusEditor`, so
// the dialog holds it itself while it is open (dialogEscape.ts says why).
bindDialogEscape(
  () => open(),
  () => open.set(false),
);

const devices = signal<MobileDevice[] | null>(null);
const deviceError = signal<string | null>(null);
const pairingError = signal<string | null>(null);

/** The backend's message for a failed command, as the reference shows it. */
function messageOf(e: unknown): string {
  if (e && typeof e === "object" && "message" in e) return String((e as IdeError).message);
  return e instanceof Error ? e.message : String(e);
}

/** Reads the paired devices, and asks for a pairing code; both fail on the web backend. */
async function refresh(): Promise<void> {
  try {
    devices.set(await call(invoke<MobileDevice[]>("mobile_devices", {})));
    deviceError.set(null);
  } catch (e) {
    devices.set(null);
    deviceError.set(messageOf(e));
  }
  try {
    await call(invoke<unknown>("mobile_pair", {}));
    pairingError.set(null);
  } catch (e) {
    pairingError.set(messageOf(e));
  }
}

/** Opens the dialog and reads what the backend can answer. */
export function openPairMobileDialog(): void {
  devices.set(null);
  deviceError.set(null);
  pairingError.set(null);
  open.set(true);
  void refresh();
}

const deviceNames = computed(() => devices()?.map((d) => d.name) ?? []);

export function PairMobileDialog() {
  return (
    <Dialog
      open={open()}
      onOpenChange={(e) => {
        if (!e.open) open.set(false);
      }}
      accessibilityLabel="Pair Mobile Device with This Computer"
      class="bg-popover rounded-md border border-border"
      style={{ width: 460, height: 353, ...centreMargin(460, 353) }}
    >
      <View class="gap-2 p-3" style={{ width: 440, height: 333 }}>
        <Text class="text-[13px] font-semibold text-fg">Pair Mobile Device with This Computer</Text>
        <If when={!!pairingError()}>
          <Text class="text-[12px] text-destructive py-2">{pairingError()}</Text>
        </If>
        <Text class="text-[13px] text-fg-muted">
          The phone works with this computer's projects, agents, databases and repositories.
        </Text>
        <Text class="text-[13px] text-fg-muted">Paired Devices</Text>
        <Scroll class="flex-1">
          <View class="gap-0.5">
            <If when={!!deviceError()}>
              <Text class="text-[12px] text-destructive py-2">{deviceError()}</Text>
            </If>
            <Each of={deviceNames()} key={(name: string) => name}>
              {(name: () => string) => <Text class="text-[13px] font-medium text-fg">{name()}</Text>}
            </Each>
          </View>
        </Scroll>
        <View class="flex-row gap-3 justify-end">
          <Button
            accessibilityLabel="Try Again"
            onPress={() => void refresh()}
            class="h-7 rounded-md bg-bg-control px-4"
          >
            <Text class="text-[13px] text-fg">Try Again</Text>
          </Button>
          <Button accessibilityLabel="Close" onPress={() => open.set(false)} class="h-7 rounded-md bg-bg-control px-4">
            <Text class="text-[13px] text-fg">Close</Text>
          </Button>
        </View>
      </View>
    </Dialog>
  );
}
