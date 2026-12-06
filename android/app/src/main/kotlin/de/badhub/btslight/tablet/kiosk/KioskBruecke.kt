package de.badhub.btslight.tablet.kiosk

import android.webkit.JavascriptInterface

/**
 * `window.btsKiosk`: sagt der Feldwahl (`/felder`), was diese App kann. Die
 * Seite zeigt die Kachel „Check-In" in der App nur, wenn `checkin()` da ist —
 * ältere App-Fassungen ließen badhub.de nicht durch (siehe `AdressFilter`).
 * Nur feste Wahrheitswerte, nichts über das Gerät: Die Brücke hängt auch an
 * der badhub-Seite.
 */
class KioskBruecke {
    @JavascriptInterface
    fun checkin(): Boolean = true
}
