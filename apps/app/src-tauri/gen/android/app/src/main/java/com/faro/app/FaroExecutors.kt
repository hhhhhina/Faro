package com.faro.app

import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors

internal object FaroExecutors {
    /** Single-threaded executor for fast local SQLite/JNI alarm and widget operations. */
    val io: ExecutorService = Executors.newSingleThreadExecutor { runnable ->
        Thread(runnable, "faro-io").apply { isDaemon = true }
    }
}
