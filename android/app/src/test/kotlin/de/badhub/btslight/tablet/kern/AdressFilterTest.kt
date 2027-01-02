package de.badhub.btslight.tablet.kern

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class AdressFilterTest {
    private val f = AdressFilter("192.168.16.100")

    @Test
    fun nur_der_gefundene_host_auf_8088_ist_erlaubt() {
        assertTrue(f.erlaubt("http://192.168.16.100:8088/felder"))
        assertTrue(f.erlaubt("http://192.168.16.100:8088/court/H1F3?x=1"))
        assertTrue(f.erlaubt("http://192.168.16.100:8088"))
        assertTrue(f.erlaubt("about:blank"))
    }

    @Test
    fun feldwahl_des_slave_pcs_fuehrt_auf_lokale_zaehlseiten() {
        // Der Slave-PC der fernen Halle verlinkt seit ADR 0112 auf sich
        // selbst. Die badhub-Adresse derselben Seite bleibt gesperrt — genau
        // daran scheiterte der Tipp aufs Feld am 02.01.2027.
        assertTrue(f.erlaubt("http://192.168.16.100:8088/court/47"))
        assertTrue(f.erlaubt("http://192.168.16.100:8088/court/demo"))
        assertTrue(f.erlaubt("http://192.168.16.100:8088/anzeige?layout=tafel&court=47"))
        assertFalse(
            f.erlaubt("https://badhub.de/bts-relay/a1b2c3d4-e5f6-7890-abcd-ef1234567890/court/47"),
        )
    }

    @Test
    fun alles_andere_wird_verworfen() {
        // Kein Internet, kein TLS-Port, kein fremdes Schema — das ersetzt den
        // Web-Filter von Fully PLUS.
        assertFalse(f.erlaubt("https://badhub.de/spieler/123/live"))
        assertFalse(f.erlaubt("https://badhub.de/"))
        assertFalse(f.erlaubt("http://192.168.16.100:8443/felder"))
        assertFalse(f.erlaubt("https://192.168.16.100:8443/felder"))
        assertFalse(f.erlaubt("http://192.168.16.101:8088/felder"))
        assertFalse(f.erlaubt("http://192.168.16.100/felder"))
        assertFalse(f.erlaubt("intent://scan/#Intent;scheme=zxing;end"))
        assertFalse(f.erlaubt("javascript:alert(1)"))
        assertFalse(f.erlaubt(null))
        assertFalse(f.erlaubt("kein url"))
    }

    @Test
    fun schema_grossschreibung_und_userinfo_werden_verworfen() {
        // java.net.URI lässt das Schema in der Groß-/Kleinschreibung des
        // Eingabestrings — kein `equalsIgnoreCase` in `erlaubt`, deshalb
        // absichtlich fail-closed statt eine RFC-3986-konforme
        // Normalisierung nachzubauen.
        assertFalse(f.erlaubt("HTTP://192.168.16.100:8088/felder"))
        // Userinfo hat in unseren Adressen nichts verloren; `URI.host` liest
        // trotz `user@` weiterhin den echten Host — ohne den expliziten
        // Userinfo-Check wäre das hier fälschlich erlaubt.
        assertFalse(f.erlaubt("http://user@192.168.16.100:8088/felder"))
    }

    private val guid = "0EA5FD86-A64F-4445-A8DE-BAE3DBF762BA"

    @Test
    fun die_hallen_check_in_seite_auf_badhub_ist_erlaubt() {
        assertTrue(f.erlaubt("https://badhub.de/checkin/$guid/halle"))
        assertTrue(f.erlaubt("https://badhub.de/checkin/${guid.lowercase()}/halle"))
        assertTrue(f.erlaubt("https://badhub.de/checkin/$guid/halle#klasse=3"))
        assertTrue(f.erlaubt("https://badhub.de/checkin/$guid/zeitplan"))
        assertTrue(f.erlaubt("https://badhub.de:443/checkin/$guid/halle"))
    }

    @Test
    fun rund_um_den_check_in_bleibt_alles_gesperrt() {
        // Handy-Seite, TL-Endpunkte, Aushang, andere Wege auf badhub.
        assertFalse(f.erlaubt("https://badhub.de/checkin/$guid"))
        assertFalse(f.erlaubt("https://badhub.de/checkin/$guid/tl/state"))
        assertFalse(f.erlaubt("https://badhub.de/checkin/$guid/aushang"))
        assertFalse(f.erlaubt("https://badhub.de/checkin/$guid/halle/../../admin"))
        assertFalse(f.erlaubt("https://badhub.de/checkin/$guid%2F..%2Fadmin/halle"))
        assertFalse(f.erlaubt("https://badhub.de/checkin/kein-guid/halle"))
        // Falsches Schema, fremder Host, Port, Userinfo.
        assertFalse(f.erlaubt("http://badhub.de/checkin/$guid/halle"))
        assertFalse(f.erlaubt("https://test.badhub.de/checkin/$guid/halle"))
        assertFalse(f.erlaubt("https://badhub.de.example.com/checkin/$guid/halle"))
        assertFalse(f.erlaubt("https://badhub.de:8443/checkin/$guid/halle"))
        assertFalse(f.erlaubt("https://x@badhub.de/checkin/$guid/halle"))
    }
}
