package dev.voiceo.app

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Test
import java.io.ByteArrayInputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder

class TranscribeInputTest {
    private fun wav(channels: Int = 1, rate: Int = 16000, bits: Int = 16, extra: Int = 0): ByteArray {
        val samples = shortArrayOf(0, 16384, -16384)
        val b = ByteBuffer.allocate(64 + extra).order(ByteOrder.LITTLE_ENDIAN)
        b.put("RIFF".toByteArray()).putInt(0).put("WAVE".toByteArray())
        // an unknown chunk of odd length before the format, as some recorders write it
        if (extra > 0) b.put("LIST".toByteArray()).putInt(extra - 9).position(b.position() + extra - 8)
        b.put("fmt ".toByteArray()).putInt(16)
        b.putShort(1).putShort(channels.toShort()).putInt(rate).putInt(rate * channels * bits / 8)
        b.putShort((channels * bits / 8).toShort()).putShort(bits.toShort())
        b.put("data".toByteArray()).putInt(samples.size * 2)
        samples.forEach { b.putShort(it) }
        return b.array().copyOf(b.position())
    }

    @Test
    fun readsPcm16Mono16k() {
        val expected = floatArrayOf(0f, 0.5f, -0.5f)
        assertArrayEquals(expected, Dsp.fromWav(wav()), 0.0001f)
        assertArrayEquals(expected, Dsp.fromWav(wav(extra = 14)), 0.0001f)
        assertArrayEquals(expected, Dsp.fromWav(Dsp.toWav(expected)), 0.0001f)
    }

    @Test
    fun rejectsEveryOtherFormat() {
        val cut = wav().let { it.copyOf(it.size - 2) }
        for (bad in listOf(wav(channels = 2), wav(rate = 44100), wav(bits = 8), cut, "not a wav file".toByteArray(), ByteArray(0))) {
            assertThrows(IllegalArgumentException::class.java) { Dsp.fromWav(bad) }
        }
    }

    @Test
    fun stopsAtTheSizeLimit() {
        val data = ByteArray(200_000) { it.toByte() }
        assertArrayEquals(data, readAtMost(ByteArrayInputStream(data), data.size))
        assertNull(readAtMost(ByteArrayInputStream(data), data.size - 1))
        assertEquals(0, readAtMost(ByteArrayInputStream(ByteArray(0)), 10)!!.size)
    }
}
