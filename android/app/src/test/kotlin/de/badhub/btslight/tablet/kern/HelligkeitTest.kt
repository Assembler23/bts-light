package de.badhub.btslight.tablet.kern

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class HelligkeitTest {
    @Test
    fun ohne_oder_mit_unbekannter_wahl_gilt_der_standard() {
        assertEquals(Helligkeit.STANDARD, Helligkeit.aus(null))
        assertEquals(Helligkeit.STANDARD, Helligkeit.aus(""))
        assertEquals(Helligkeit.STANDARD, Helligkeit.aus("grell"))
    }

    @Test
    fun standard_ist_zwanzig_prozent() {
        assertEquals(0.2f, Helligkeit.STANDARD.fensterwert, 0.0001f)
    }

    @Test
    fun jede_stufe_ueberlebt_speichern_und_laden() {
        for (h in Helligkeit.values()) assertEquals(h, Helligkeit.aus(h.kennung))
    }

    @Test
    fun stufen_steigen_und_schalten_den_schirm_nie_aus() {
        val werte = Helligkeit.values().map { it.fensterwert }
        assertEquals(werte.sorted().distinct(), werte)
        assertTrue(werte.all { it > 0f && it <= 1f })
    }

    @Test
    fun beschriftung_nennt_den_prozentwert() {
        assertEquals(
            listOf("Dunkel (20 %)", "Normal (30 %)", "Hell (60 %)"),
            Helligkeit.values().map { it.beschriftung },
        )
    }
}
