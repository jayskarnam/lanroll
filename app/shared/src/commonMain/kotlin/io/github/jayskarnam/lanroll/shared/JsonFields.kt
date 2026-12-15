package io.github.jayskarnam.lanroll.shared

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.longOrNull

/**
 * Reading JSON with kotlinx.serialization's parser and explicit field mapping.
 * Every missing or wrong-typed field is a [FormatException], never a crash.
 */
internal object Js {
    private val json = Json { ignoreUnknownKeys = true }

    fun parse(text: String): JsonElement =
        try {
            json.parseToJsonElement(text)
        } catch (e: Exception) {
            throw FormatException("not valid JSON")
        }

    fun obj(text: String): JsonObject = parse(text) as? JsonObject ?: throw FormatException("expected a JSON object")

    fun array(text: String): JsonArray = parse(text) as? JsonArray ?: throw FormatException("expected a JSON array")

    fun encode(fields: Map<String, Any?>): String = JsonObject(fields.mapValues { (_, v) -> element(v) }).toString()

    private fun element(v: Any?): JsonElement = when (v) {
        null -> JsonNull
        is String -> JsonPrimitive(v)
        is Number -> JsonPrimitive(v)
        is Boolean -> JsonPrimitive(v)
        is List<*> -> JsonArray(v.map { element(it) })
        else -> throw IllegalArgumentException("can't encode ${v::class}")
    }
}

internal fun JsonElement.asObject(): JsonObject = this as? JsonObject ?: throw FormatException("expected a JSON object")

private fun JsonObject.prim(key: String): JsonPrimitive? = when (val v = this[key]) {
    null, is JsonNull -> null
    is JsonPrimitive -> v
    else -> throw FormatException("`$key` has the wrong type")
}

internal fun JsonObject.string(key: String): String = stringOrNull(key) ?: throw FormatException("`$key` is missing")

internal fun JsonObject.stringOrNull(key: String): String? {
    val p = prim(key) ?: return null
    if (!p.isString) throw FormatException("`$key` must be text")
    return p.content
}

internal fun JsonObject.long(key: String): Long = longOrNull(key) ?: throw FormatException("`$key` is missing")

internal fun JsonObject.longOrNull(key: String): Long? {
    val p = prim(key) ?: return null
    if (p.isString) throw FormatException("`$key` must be a number")
    return p.longOrNull ?: throw FormatException("`$key` must be a whole number")
}

internal fun JsonObject.bool(key: String, default: Boolean = false): Boolean {
    val p = prim(key) ?: return default
    if (p.isString) throw FormatException("`$key` must be true or false")
    return p.booleanOrNull ?: throw FormatException("`$key` must be true or false")
}

internal fun JsonObject.objOrNull(key: String): JsonObject? = when (val v = this[key]) {
    null, is JsonNull -> null
    is JsonObject -> v
    else -> throw FormatException("`$key` must be an object")
}

internal fun JsonObject.array(key: String): JsonArray =
    this[key] as? JsonArray ?: throw FormatException("`$key` must be a list")
