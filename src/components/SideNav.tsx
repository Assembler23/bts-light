// Persistente Seitenleiste: von jedem Bereich direkt in jeden anderen, ohne
// Zurück-Button. Jeder Reiter ist immer klickbar (Spec
// einstellungen-entschlacken): Ist eine Funktion aus, trägt er die Marke
// „aus“ und zeigt beim Öffnen seine Einschalt-Seite.
import {
  Activity,
  ClipboardList,
  LayoutGrid,
  type LucideIcon,
  Gavel,
  Megaphone,
  SlidersHorizontal,
  Tablet,
  Trophy,
  Tv,
  UserCheck,
  Workflow,
  Wrench,
} from "lucide-react";
import type { AppConfig } from "../types";
import { wirksameTurnierGuid } from "../tournamentGuid";

/** Bereiche, die über die Seitenleiste erreichbar sind. */
export type NavView =
  | "dashboard"
  | "fields"
  | "spielbetrieb"
  | "tablets"
  | "tlweb"
  | "checkin"
  | "officials"
  | "announce"
  | "monitors"
  | "winners"
  | "settings"
  | "maintenance";

interface NavItem {
  view: NavView;
  label: string;
  icon: LucideIcon;
  /** false → kleine Marke „aus“. Der Reiter bleibt klickbar und zeigt dann
   *  seine Einschalt-Seite (Spec einstellungen-entschlacken). */
  an: boolean;
}

function items(config: AppConfig): NavItem[] {
  return [
    { view: "dashboard", label: "Status", icon: Activity, an: true },
    { view: "fields", label: "Spielübersicht", icon: LayoutGrid, an: true },
    // Feldvergabe, Prognose, Aufruf-Timer, Meetingpoint — früher auf der
    // Einstellungsseite.
    { view: "spielbetrieb", label: "Spielbetrieb", icon: Workflow, an: true },
    { view: "tablets", label: "Tablets", icon: Tablet, an: true },
    {
      view: "tlweb",
      label: "Turnierleitung",
      icon: ClipboardList,
      an: config.tl_web?.enabled ?? false,
    },
    // „aus“ auch ohne Turnier-Kennung: Dann lässt sich der Check-In gar
    // nicht einschalten — der Reiter sagt warum und springt zum Feld.
    {
      view: "checkin",
      label: "Check-In",
      icon: UserCheck,
      an: config.checkin.enabled && wirksameTurnierGuid(config) !== "",
    },
    {
      view: "officials",
      label: "Schiedsrichter",
      icon: Gavel,
      an: config.officials?.enabled ?? false,
    },
    { view: "announce", label: "Ansagen", icon: Megaphone, an: config.announce.enabled },
    { view: "monitors", label: "Monitore", icon: Tv, an: config.court_monitor.enabled },
    { view: "winners", label: "Siegerehrung", icon: Trophy, an: config.court_monitor.enabled },
    { view: "settings", label: "Einstellungen", icon: SlidersHorizontal, an: true },
    { view: "maintenance", label: "Wartung", icon: Wrench, an: true },
  ];
}

export function SideNav({
  current,
  config,
  onNavigate,
}: {
  current: NavView;
  config: AppConfig;
  onNavigate: (view: NavView) => void;
}) {
  return (
    <nav className="flex w-44 shrink-0 flex-col gap-1 border-r border-slate-200 bg-white p-2">
      {items(config).map((item) => {
        const Icon = item.icon;
        const active = current === item.view;
        return (
          <button
            key={item.view}
            onClick={() => onNavigate(item.view)}
            title={item.an ? item.label : `${item.label} – ausgeschaltet, hier einschalten`}
            aria-current={active ? "page" : undefined}
            className={`flex items-center gap-2.5 rounded-lg px-3 py-2 text-left text-sm
                        font-medium transition-colors ${
                          active
                            ? "bg-slate-800 text-white"
                            : "text-slate-700 hover:bg-slate-100"
                        }`}
          >
            <Icon size={17} strokeWidth={2} className="shrink-0" />
            <span className="min-w-0 flex-1 truncate">{item.label}</span>
            {!item.an && (
              <span
                className={`shrink-0 rounded px-1.5 py-0.5 text-[10px] font-semibold uppercase
                            tracking-wide ${
                              active ? "bg-slate-700 text-slate-300" : "bg-slate-100 text-slate-400"
                            }`}
              >
                aus
              </span>
            )}
          </button>
        );
      })}
    </nav>
  );
}
