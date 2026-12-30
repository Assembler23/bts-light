package de.badhub.btslight.tablet.kern

/**
 * Fensterhelligkeit im Kiosk, wählbar im Hüllen-Menü. Der Bildschirm bleibt
 * den ganzen Turniertag an; wie hell er sein muss, zeigt sich erst in der
 * Halle. Gespeichert wird die [kennung], nicht der Prozentwert — so lassen
 * sich die Werte später nachstellen, ohne dass Tablets auf alten stehen bleiben.
 */
enum class Helligkeit(val kennung: String, val prozent: Int, private val bezeichnung: String) {
    Dunkel("dunkel", 20, "Dunkel"),
    Normal("normal", 30, "Normal"),
    Hell("hell", 60, "Hell");

    /** Wert für `WindowManager.LayoutParams.screenBrightness` (0..1). */
    val fensterwert: Float get() = prozent / 100f

    val beschriftung: String get() = "$bezeichnung ($prozent %)"

    companion object {
        /** Voreinstellung: dunkel, damit der Akku einen Turniertag (8–22 Uhr) möglichst übersteht. */
        val STANDARD = Dunkel

        /** Nichts oder Unbekanntes gespeichert → [STANDARD]. */
        fun aus(kennung: String?): Helligkeit = values().firstOrNull { it.kennung == kennung } ?: STANDARD
    }
}
