package com.dpp.multistation

import android.content.Context
import android.net.Uri
import android.provider.DocumentsContract
import java.io.FileNotFoundException
import java.util.UUID

/** Проверка SAF-папки: создать небольшой файл, прочитать его и удалить. */
object SafFolder {
    /** null — запись работает; иначе текст ошибки. Обращается к провайдеру — не вызывать из UI-потока. */
    fun writeProbe(context: Context, treeUri: Uri): String? {
        val resolver = context.contentResolver
        val perms = resolver.persistedUriPermissions.firstOrNull { it.uri == treeUri }
        if (perms == null) return "Нет постоянного доступа к папке — выберите её заново"
        if (!perms.isWritePermission) return "Выдан только доступ на чтение — выберите папку заново и разрешите запись"
        var doc: Uri? = null
        // Уникальное имя: проба не должна совпасть с файлом пользователя (её потом удаляем).
        val id = UUID.randomUUID().toString()
        return try {
            val treeDoc = DocumentsContract.buildDocumentUriUsingTree(
                treeUri, DocumentsContract.getTreeDocumentId(treeUri)
            )
            val created = DocumentsContract.createDocument(resolver, treeDoc, "text/plain", "MultiStation-probe-${id.take(8)}.txt")
                ?: return "Папка не разрешает создавать файлы"
            doc = created
            val marker = "MultiStation SAF probe $id"
            resolver.openOutputStream(created, "w")?.use { it.write(marker.toByteArray(Charsets.UTF_8)) }
                ?: return "Не удалось открыть файл для записи"
            val readBack = resolver.openInputStream(created)?.use { it.readBytes().toString(Charsets.UTF_8) }
                ?: return "Не удалось открыть файл для чтения"
            if (readBack != marker) return "Прочитано не то, что записано"
            null
        } catch (e: SecurityException) {
            "Нет разрешения на запись: ${e.message ?: "SecurityException"}"
        } catch (e: FileNotFoundException) {
            "Файл не создан: ${e.message ?: "FileNotFoundException"}"
        } catch (e: Exception) {
            "Ошибка записи: ${e.message ?: e.javaClass.simpleName}"
        } finally {
            doc?.let {
                try {
                    DocumentsContract.deleteDocument(resolver, it)
                } catch (_: Exception) {
                }
            }
        }
    }
}
