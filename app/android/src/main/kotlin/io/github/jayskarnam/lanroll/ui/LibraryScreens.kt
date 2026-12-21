package io.github.jayskarnam.lanroll.ui

import android.graphics.BitmapFactory
import android.util.LruCache
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.PlayCircle
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import io.github.jayskarnam.lanroll.LanrollApplication
import io.github.jayskarnam.lanroll.kit.AppModel
import io.github.jayskarnam.lanroll.kit.UiState
import io.github.jayskarnam.lanroll.shared.Asset
import io.github.jayskarnam.lanroll.shared.Kind
import io.github.jayskarnam.lanroll.shared.ThumbSize
import kotlinx.coroutines.launch

/** Covers the NAS's photos until the person unlocks. */
@Composable
fun LockedScreen(app: LanrollApplication, title: String, onUnlock: () -> Unit) {
    val scope = rememberCoroutineScope()
    val unlock = { scope.launch { if (app.presence.unlock()) onUnlock() } }
    Page(title) { padding ->
        Column(
            Modifier.fillMaxSize().padding(padding).padding(32.dp),
            Arrangement.spacedBy(16.dp, Alignment.CenterVertically), Alignment.CenterHorizontally,
        ) {
            Icon(Icons.Outlined.Lock, null, Modifier.size(48.dp), tint = Palette.teal)
            Heading("The photos on your NAS are locked")
            BigButton("Unlock") { unlock() }
        }
    }
}

/** Small thumbnails already fetched, in memory only: nothing from the NAS is written to the phone. */
private val thumbs = LruCache<String, ImageBitmap>(300)

private suspend fun AppModel.image(id: String, size: ThumbSize): ImageBitmap? {
    val key = "$id-${size.wire}"
    thumbs.get(key)?.let { return it }
    val jpeg = thumbnail(id, size) ?: return null
    return BitmapFactory.decodeByteArray(jpeg, 0, jpeg.size)?.asImageBitmap()?.also { if (size == ThumbSize.SMALL) thumbs.put(key, it) }
}

@Composable
private fun Thumb(model: AppModel, asset: Asset, modifier: Modifier) {
    val image by produceState<ImageBitmap?>(null, asset.id) { value = model.image(asset.id, ThumbSize.SMALL) }
    Box(modifier.background(Palette.tealTint)) {
        image?.let { Image(it, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop) }
        if (asset.kind == Kind.VIDEO) Icon(Icons.Filled.PlayCircle, null, Modifier.align(Alignment.BottomEnd).padding(4.dp), tint = Color.White)
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun LibraryScreen(app: LanrollApplication, state: UiState) {
    val scope = rememberCoroutineScope()
    var assets by remember { mutableStateOf(emptyList<Asset>()) }
    var cursor by remember { mutableStateOf<String?>(null) }
    var loaded by remember { mutableStateOf(false) }
    var loading by remember { mutableStateOf(false) }
    var open by remember { mutableStateOf<Asset?>(null) }

    suspend fun load(fresh: Boolean) {
        if (loading || (!fresh && cursor == null)) return
        loading = true
        app.model.assets(if (fresh) null else cursor)?.let { page ->
            assets = (if (fresh) page.assets else assets + page.assets).distinctBy { it.id }
            cursor = page.nextCursor
            loaded = true
        }
        loading = false
    }
    LaunchedEffect(Unit) { load(fresh = true) }

    open?.let { asset ->
        BackHandler { open = null }
        AssetScreen(app, state, asset, onBack = { open = null }) {
            assets = assets - asset
            open = null
        }
        return
    }
    Page("On your NAS") { padding ->
        PullToRefreshBox(loading, { scope.launch { load(fresh = true) } }, Modifier.fillMaxSize().padding(padding)) {
            LazyVerticalGrid(GridCells.Adaptive(110.dp), Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(2.dp), horizontalArrangement = Arrangement.spacedBy(2.dp)) {
                items(assets, key = { it.id }) { asset ->
                    if (asset == assets.last()) LaunchedEffect(asset.id) { scope.launch { load(fresh = false) } }
                    Thumb(app.model, asset, Modifier.aspectRatio(1f).clickable { open = asset }.semantics { contentDescription = asset.filename })
                }
            }
            if (loaded && assets.isEmpty()) Quiet("Nothing on your NAS yet.", Modifier.align(Alignment.Center))
        }
    }
}

@Composable
private fun AssetScreen(app: LanrollApplication, state: UiState, asset: Asset, onBack: () -> Unit, onDeleted: () -> Unit) {
    var confirm by remember { mutableStateOf(false) }
    var saved by remember(asset.id) { mutableStateOf(false) }
    var tried by remember(asset.id) { mutableStateOf(false) }
    val image by produceState<ImageBitmap?>(null, asset.id) {
        value = app.model.image(asset.id, ThumbSize.MEDIUM)
        tried = true
    }
    Page(asset.filename, onBack) { padding ->
        Column(Modifier.fillMaxSize().padding(padding).padding(20.dp), Arrangement.spacedBy(12.dp), Alignment.CenterHorizontally) {
            Box(Modifier.weight(1f).fillMaxWidth(), Alignment.Center) {
                val shown = image
                when {
                    shown != null -> Image(shown, asset.filename, Modifier.fillMaxSize(), contentScale = ContentScale.Fit)
                    tried -> Quiet("No preview")
                    else -> CircularProgressIndicator()
                }
            }
            asset.takenAt?.let { Quiet(shortTime(it * 1000)) }
            BigButton(if (saved) "Saved to this phone" else "Save to this phone", enabled = !saved, busy = state.busy) {
                app.scope.launch { saved = app.model.download(asset) { app.photos.save(asset) } }
            }
            BigButton("Delete from NAS", color = Palette.red, enabled = !state.busy) { confirm = true }
        }
    }
    if (confirm) {
        Confirm(
            "Move to the NAS Trash?", "It stays in the Trash for 30 days, then is deleted for good. You'll be asked to unlock.",
            "Move to Trash", { confirm = false },
        ) { app.scope.launch { if (app.model.delete(asset)) onDeleted() } }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TrashScreen(app: LanrollApplication) {
    val scope = rememberCoroutineScope()
    var items by remember { mutableStateOf<List<Asset>?>(null) }
    var loading by remember { mutableStateOf(false) }
    // The ids to delete for good; an empty list means everything.
    var purging by remember { mutableStateOf<List<String>?>(null) }
    suspend fun reload() {
        loading = true
        app.model.trash()?.let { items = it }
        loading = false
    }
    LaunchedEffect(Unit) { reload() }

    Page("Trash", actions = { if (!items.isNullOrEmpty()) TextButton({ purging = emptyList() }) { Text("Empty", color = Palette.red) } }) { padding ->
        PullToRefreshBox(loading, { scope.launch { reload() } }, Modifier.fillMaxSize().padding(padding)) {
            LazyColumn(Modifier.fillMaxSize()) {
                if (items?.isEmpty() == true) item { Quiet("The Trash is empty.", Modifier.padding(20.dp)) }
                items(items.orEmpty(), key = { it.id }) { a ->
                    Row(Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 8.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
                        Thumb(app.model, a, Modifier.size(64.dp).clip(RoundedCornerShape(8.dp)))
                        Column(Modifier.weight(1f)) {
                            Text(a.filename, maxLines = 1)
                            a.purgeAt?.let { Quiet("Deleted for good ${shortDate(it * 1000)}") }
                            Row {
                                TextButton({ app.scope.launch { if (app.model.restore(a)) reload() } }) { Text("Restore") }
                                TextButton({ purging = listOf(a.id) }) { Text("Delete", color = Palette.red) }
                            }
                        }
                    }
                }
            }
        }
    }
    purging?.let { ids ->
        Confirm(
            if (ids.isEmpty()) "Empty the Trash?" else "Delete for good?", "This can't be undone. You'll be asked to unlock.",
            "Delete for good", { purging = null },
        ) { app.scope.launch { if (app.model.purge(ids.ifEmpty { null })) reload() } }
    }
}
