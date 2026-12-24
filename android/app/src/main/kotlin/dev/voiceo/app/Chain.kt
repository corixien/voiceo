package dev.voiceo.app

/** A provider priority list: the first enabled, ready provider that answers wins. */
object Chain {
    class Result<T>(val answered: Boolean, val value: T?, val errors: List<Exception>)

    fun <T> first(order: List<Pair<String, Boolean>>, ready: (String) -> Boolean, call: (String) -> T): Result<T> {
        val errors = mutableListOf<Exception>()
        for ((id, enabled) in order) {
            if (!enabled || !ready(id)) continue
            try {
                return Result(true, call(id), errors)
            } catch (e: InterruptedException) {
                throw e
            } catch (e: Exception) {
                errors.add(e)
            }
        }
        return Result(false, null, errors)
    }
}
