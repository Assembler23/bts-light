// Unterreiter „Einstellungen“ im Reiter Tablets (Spec
// einstellungen-entschlacken): PIN, Zähltafelbediener, Vereine, Ballzähler,
// Behandlungspause. Früher auf der Einstellungsseite.
import { Image, KeyRound, Stethoscope, Target, Users } from "lucide-react";
import type { AppConfig } from "../../types";
import {
  pinEingabe,
  richtzeitMinuten,
  richtzeitSekunden,
} from "../../io/einstellungTeile.mjs";
import {
  Abschnitt,
  Field,
  Haken,
  SectionHeader,
  SpeicherMeldung,
  SpeichernZeile,
  WirkHinweis,
} from "./bausteine";
import { useFormular, useTeilSpeichern } from "./teilSpeichern";

interface Props {
  config: AppConfig;
  onConfigSaved: (c: AppConfig) => void;
}

export function TabletEinstellungen(props: Props) {
  return (
    <div className="flex flex-col gap-4">
      <PinAbschnitt {...props} />
      <ZaehltafelAbschnitt {...props} />
      <VereineAbschnitt {...props} />
      <BallzaehlerAbschnitt {...props} />
      <BehandlungspauseAbschnitt {...props} />
    </div>
  );
}

function PinAbschnitt({ config, onConfigSaved }: Props) {
  const { lage, speichern } = useTeilSpeichern(onConfigSaved);
  const f = useFormular(config, (c) => ({ pin: c.tablet_settings_pin ?? "0000" }));
  return (
    <Abschnitt id="section-tablet-pin">
      <SectionHeader icon={KeyRound}>Tablet-Einstellungs-PIN</SectionHeader>
      <Field
        label="PIN"
        value={f.werte.pin}
        onChange={(v) => f.setze({ pin: pinEingabe(v) })}
        placeholder="0000"
        type="tel"
      />
      <p className="text-xs text-slate-500">
        Schützt das Zahnrad-Menü am Zähltablett (Feld wechseln ohne QR). Nur
        Ziffern; leer wird „0000“. Reiner Bedien-Schutz – die echte
        Kiosk-Sperre macht der Kiosk-Browser (eigener Exit-PIN).
      </p>
      <SpeichernZeile
        dirty={f.dirty}
        lage={lage}
        onSpeichern={async () => {
          const neu = await speichern([{ abschnitt: "tablet_pin", pin: f.werte.pin }]);
          if (neu) f.uebernehmen(neu);
        }}
        onVerwerfen={f.verwerfen}
      />
      <WirkHinweis art="zuweisung" />
    </Abschnitt>
  );
}

function ZaehltafelAbschnitt({ config, onConfigSaved }: Props) {
  const { lage, speichern } = useTeilSpeichern(onConfigSaved);
  return (
    <Abschnitt id="section-zaehltafel">
      <SectionHeader icon={Users}>Zähltafelbediener</SectionHeader>
      <p className="text-xs text-slate-500">
        Wie im Original-BTS: der <strong>Verlierer</strong> eines regulär
        beendeten Spiels kommt in eine Warteschlange und ist als nächster
        Zähltafelbediener dran. Die Reihenfolge siehst und pflegst du in der
        Spielübersicht. (Walkover/Aufgabe erzeugen keinen Eintrag.)
      </p>
      <Haken
        checked={config.scorekeeper?.enabled ?? false}
        disabled={lage.art === "laeuft"}
        onChange={(v) =>
          void speichern([{ abschnitt: "schalter", funktion: "zaehltafel", an: v }])
        }
      >
        Zähltafelbediener-Warteschlange führen
      </Haken>
      <SpeicherMeldung lage={lage} />
      <WirkHinweis art="sofort" />
    </Abschnitt>
  );
}

function VereineAbschnitt({ config, onConfigSaved }: Props) {
  const { lage, speichern } = useTeilSpeichern(onConfigSaved);
  const d = config.display ?? { show_club_names: false, show_club_logos: false };
  const setze = (teil: Partial<typeof d>) =>
    void speichern([{ abschnitt: "vereine", ...d, ...teil }]);
  return (
    <Abschnitt id="section-vereine">
      <SectionHeader icon={Image}>Vereine anzeigen</SectionHeader>
      <p className="text-xs text-slate-500">
        Zeigt auf dem <strong>Tablet-Spielzettel</strong> optional den Verein zu
        jedem Spieler. Gilt für alle Tablets, nicht je Gerät. Standardmäßig aus.
        Die Turnierleitungs-Oberfläche stellt das je Profil ein (Reiter
        Turnierleitung), die Monitore unter „Vor/Unter dem Namen“ (Reiter
        Monitore).
      </p>
      <Haken
        checked={d.show_club_names}
        disabled={lage.art === "laeuft"}
        onChange={(v) => setze({ show_club_names: v })}
      >
        Vereinsnamen anzeigen
      </Haken>
      <Haken
        checked={d.show_club_logos}
        disabled={lage.art === "laeuft"}
        onChange={(v) => setze({ show_club_logos: v })}
      >
        Vereinslogos anzeigen
      </Haken>
      <p className="text-xs text-slate-500">
        Die Logos kommen aus dem badhub-Bestand (wie auf der Siegerliste). Zu
        einem Verein ohne hinterlegtes Logo bleibt die Zeile ohne Wappen.
      </p>
      <SpeicherMeldung lage={lage} />
      <WirkHinweis art="zuweisung" />
    </Abschnitt>
  );
}

function BallzaehlerAbschnitt({ config, onConfigSaved }: Props) {
  const { lage, speichern } = useTeilSpeichern(onConfigSaved);
  return (
    <Abschnitt id="section-ballzaehler">
      <SectionHeader icon={Target}>Ballzähler</SectionHeader>
      <p className="text-xs text-slate-500">
        Am <strong>Zähl-Tablet</strong> erscheint in der Kopfzeile ein Zähler
        für die verbrauchten Bälle. Die Zahl geht mit dem Ergebnis nach{" "}
        <strong>BTP</strong>; die Turnierleitungssicht zeigt sie und lässt sie
        beim Eintragen oder Korrigieren eines Ergebnisses angeben.
        Standardmäßig aus.
      </p>
      <Haken
        checked={config.shuttle_counter ?? false}
        disabled={lage.art === "laeuft"}
        onChange={(v) =>
          void speichern([{ abschnitt: "schalter", funktion: "ballzaehler", an: v }])
        }
      >
        Bälle am Tablet zählen
      </Haken>
      <SpeicherMeldung lage={lage} />
      <WirkHinweis art="zuweisung" />
    </Abschnitt>
  );
}

function BehandlungspauseAbschnitt({ config, onConfigSaved }: Props) {
  const { lage, speichern } = useTeilSpeichern(onConfigSaved);
  const f = useFormular(config, (c) => ({
    minuten: richtzeitMinuten(c.injury_guide_seconds),
  }));
  const n = Number(f.werte.minuten);
  return (
    <Abschnitt id="section-behandlungspause">
      <SectionHeader icon={Stethoscope}>Behandlungspause</SectionHeader>
      <p className="text-xs text-slate-500">
        Nach ✚ am <strong>Zähl-Tablet</strong> zählt eine Uhr die Behandlung
        hoch. Nach der <strong>Richtzeit</strong> wird sie rot und zeigt
        „Richtzeit überschritten", ebenso das Badge in der
        Turnierleitungssicht. Die Richtzeit ist eine Turnier-Vorgabe, keine
        Regel: Die Uhr zählt weiter, die Pause endet nur mit „Weiterspielen".
      </p>
      <label className="flex items-center gap-2 text-sm text-slate-600">
        Richtzeit
        <input
          type="number"
          min={1}
          max={30}
          step={1}
          value={f.werte.minuten}
          onChange={(e) => f.setze({ minuten: e.currentTarget.value })}
          className="w-20 rounded-lg border border-slate-300 px-2 py-1 text-sm"
        />
        Minuten
        {f.werte.minuten.trim() !== "" && (n < 1 || n > 30) && (
          <span className="text-xs text-amber-700">1 bis 30 — wird angepasst</span>
        )}
      </label>
      <SpeichernZeile
        dirty={f.dirty}
        lage={lage}
        onSpeichern={async () => {
          const neu = await speichern([
            {
              abschnitt: "richtzeit",
              injury_guide_seconds: richtzeitSekunden(f.werte.minuten),
            },
          ]);
          if (neu) f.uebernehmen(neu);
        }}
        onVerwerfen={f.verwerfen}
      />
      <WirkHinweis art="zuweisung" />
    </Abschnitt>
  );
}
