/**
 * The application menu: the native menu bar on macOS, the window menu bar on
 * Windows, and the same items as data for platforms that draw their own.
 *
 * The items come from the backend (`menu_model`), which is the spec the desktop
 * app renders into its macOS menu and its in-page bar: 13 menus, submenus,
 * checkable items, separators and dynamic plugin entries. Choosing an item runs
 * its action id through the action registry.
 */
import { Menu, type MenuItem } from "nsh/desktop";
import { signal } from "nsh";
import { call, invoke } from "../platform/ipc";
import { runAction } from "../platform/actions";

type MenuNode =
  | { kind: "submenu"; id: string; label: string; current?: boolean | null; children: MenuNode[] }
  | { kind: "action"; id: string; label: string; hint: string | null; arg: string | null; checked: boolean | null }
  | { kind: "placeholder"; id: string; label: string }
  | { kind: "separator" };

/** The menu spec the backend last reported, for panels that read it. */
export const menuNodes = signal<MenuNode[]>([]);

/** The app menu's own items, which the platform adds to the bar itself. */
const appMenu: MenuItem[] = [
  { role: "about" },
  { type: "separator" },
  { role: "hide" },
  { role: "hideOthers" },
  { role: "showAll" },
  { type: "separator" },
  { role: "quit" },
];

function toItem(node: MenuNode): MenuItem | false {
  switch (node.kind) {
    case "separator":
      return { type: "separator" };
    case "placeholder":
      return { label: node.label, disabled: true };
    case "action":
      return {
        label: node.label,
        shortcut: node.hint ?? undefined,
        checked: node.checked ?? undefined,
        onSelect: () => runAction(node.id, node.arg ?? undefined),
      };
    case "submenu":
      return {
        label: node.label,
        submenu: node.children.map(toItem).filter((item): item is MenuItem => item !== false),
      };
  }
}

/** Reads the menu model and publishes it, without touching the platform menu. */
async function readMenu(): Promise<MenuNode[]> {
  let nodes: MenuNode[];
  try {
    nodes = await call(invoke<MenuNode[]>("menu_model"));
  } catch {
    nodes = [];
  }
  menuNodes.set(nodes);
  return nodes;
}

/** Reads the menu and installs it as the application menu. */
export async function installMenu() {
  const nodes = await readMenu();
  const items: MenuItem[] = [
    { label: "OpenIDEA", submenu: appMenu },
    ...nodes.map(toItem).filter((item): item is MenuItem => item !== false),
  ];
  Menu.setApplicationMenu(items);
}

/** One menu's items, for a panel or a dialog that shows a menu of its own. */
export function menuById(id: string): MenuNode | undefined {
  return menuNodes().find((node) => "id" in node && node.id === id);
}

/**
 * The whole menu model as a native popup at `at`, the reference's Main Menu
 * button in the frameless title bar. `Menu.popup` takes the same items the
 * application menu does, so the depth (the backend's 13 menus go three levels
 * deep) is the platform's own rather than a redrawn cascade.
 *
 * The model is re-read first: a menu built from the launch-time copy would show
 * stale enabled state after a project switch.
 */
export async function popupMenu(at: { x: number; y: number }): Promise<void> {
  const items = (await readMenu()).map(toItem).filter((item): item is MenuItem => item !== false);
  if (items.length === 0) return;
  await Menu.popup(items, at);
}

export type { MenuNode };
