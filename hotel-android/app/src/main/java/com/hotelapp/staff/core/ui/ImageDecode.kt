package com.hotelapp.staff.core.ui

import android.graphics.BitmapFactory
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.produceState
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

sealed interface DecodedImageState {
    data object Loading : DecodedImageState
    data class Ready(val bitmap: ImageBitmap) : DecodedImageState
    data object Failed : DecodedImageState
}

fun decodeSampledImageBitmap(bytes: ByteArray, maxDimensionPx: Int = 2048): ImageBitmap? {
    if (bytes.isEmpty() || maxDimensionPx <= 0) return null
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
    if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null

    var sampleSize = 1
    while ((bounds.outWidth / sampleSize) > maxDimensionPx ||
        (bounds.outHeight / sampleSize) > maxDimensionPx
    ) {
        sampleSize *= 2
    }

    val decodeOpts = BitmapFactory.Options().apply { inSampleSize = sampleSize }
    return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, decodeOpts)?.asImageBitmap()
}

@Composable
fun rememberDecodedImageBitmap(
    bytes: ByteArray?,
    cacheKey: Any? = bytes,
    maxDimensionPx: Int = 2048,
): State<DecodedImageState> = produceState<DecodedImageState>(
    initialValue = if (bytes == null) DecodedImageState.Failed else DecodedImageState.Loading,
    key1 = cacheKey,
    key2 = bytes?.size,
) {
    if (bytes == null) {
        value = DecodedImageState.Failed
        return@produceState
    }
    value = DecodedImageState.Loading
    val decoded = withContext(Dispatchers.Default) {
        decodeSampledImageBitmap(bytes, maxDimensionPx)
    }
    value = if (decoded != null) {
        DecodedImageState.Ready(decoded)
    } else {
        DecodedImageState.Failed
    }
}
