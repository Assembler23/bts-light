package de.badhub.btslight.tablet.kern

import java.net.URI

/**
 * Die WebView folgt nur Adressen des gefundenen Turnier-PCs auf dem
 * Klartext-Port. Alles andere (Internet, TLS-Port, fremde Schemata) wird
 * verworfen — das Tablet soll im Kiosk nichts außer bts-light erreichen.
 *
 * Einzige Ausnahme (seit v0.9.484): die Hallen-Check-In-Seite auf badhub.de
 * (`/checkin/<GUID>/halle`) und ihr Zeitplan-Absprung (`…/zeitplan`), damit
 * ein Kiosk-Tablet als Check-In-Gerät dienen kann. Geprüft werden nur
 * Seitenwechsel; die Seite lädt ihre Bilder, Skripte und Daten selbst.
 */
class AdressFilter(private val host: String, private val port: Int = 8088) {
    fun erlaubt(url: String?): Boolean {
        if (url == null) return false
        if (url == "about:blank") return true
        val u = try { URI(url) } catch (e: Exception) { return false }
        // Userinfo hat in unseren Adressen nichts verloren — der Turnier-PC
        // kennt keine Anmeldung, ein `user@host` wäre nur ein Verwirr- oder
        // Umgehungsversuch (manche URL-Parser lesen den Host danach anders).
        if (u.userInfo != null) return false
        if (u.scheme == "http" && u.host == host && u.port == port) return true
        return istCheckinSeite(u)
    }

    private fun istCheckinSeite(u: URI): Boolean {
        if (u.scheme != "https" || u.host != BADHUB_HOST) return false
        if (u.port != -1 && u.port != 443) return false
        // rawPath: ein kodiertes `%2F` darf nicht als Schrägstrich durchgehen.
        return CHECKIN_PFAD.matches(u.rawPath ?: return false)
    }

    companion object {
        const val BADHUB_HOST = "badhub.de"
        private val CHECKIN_PFAD =
            Regex("^/checkin/[0-9A-Fa-f]{8}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{12}/(halle|zeitplan)/?$")
    }
}
