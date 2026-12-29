package com.didalike.app

import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors

internal object DidaExecutors {
    /** Single-threaded executor for fast local SQLite/JNI alarm and widget operations. */
    val io: ExecutorService = Executors.newSingleThreadExecutor { runnable ->
        Thread(runnable, "dida-io").apply { isDaemon = true }
    }
}
