package io.github.jayskarnam.lanroll.ui

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Typeface
import androidx.core.graphics.createBitmap
import com.google.zxing.BarcodeFormat
import com.google.zxing.qrcode.QRCodeWriter
import io.github.jayskarnam.lanroll.kit.ShownSheet

/** Draws [text] as a QR code. */
fun qrBitmap(text: String, size: Int): Bitmap {
    val bits = QRCodeWriter().encode(text, BarcodeFormat.QR_CODE, size, size)
    val pixels = IntArray(size * size) { if (bits.get(it % size, it / size)) Color.BLACK else Color.WHITE }
    return Bitmap.createBitmap(pixels, size, size, Bitmap.Config.ARGB_8888)
}

/** The recovery sheet as a page to print: the QR code and the same information as text. */
fun sheetBitmap(sheet: ShownSheet): Bitmap {
    val page = createBitmap(1240, 1754)
    val canvas = Canvas(page)
    canvas.drawColor(Color.WHITE)
    val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply { textAlign = Paint.Align.CENTER }
    fun line(text: String, y: Float, size: Float, face: Typeface = Typeface.DEFAULT) {
        paint.textSize = size
        paint.typeface = face
        canvas.drawText(text, page.width / 2f, y, paint)
    }
    val mono = Typeface.create(Typeface.MONOSPACE, Typeface.BOLD)
    line("Lanroll recovery sheet", 170f, 64f, Typeface.DEFAULT_BOLD)
    line("Lost your phone? Install Lanroll on a new one, connect to your", 260f, 34f)
    line("home Wi-Fi and scan this code. It works once. Keep it private.", 306f, 34f)
    canvas.drawBitmap(qrBitmap(sheet.qrText, 700), (page.width - 700) / 2f, 350f, null)
    val groups = sheet.code.split("-").chunked(4)
    groups.forEachIndexed { i, g -> line(g.joinToString("-"), 1140f + i * 64, 50f, mono) }
    line("NAS address: ${sheet.address}", 1330f, 32f)
    line("NAS fingerprint:", 1400f, 32f)
    sheet.fingerprint.split(" ").chunked(8).forEachIndexed { i, g -> line(g.joinToString(" "), 1450f + i * 46, 32f, Typeface.MONOSPACE) }
    return page
}
