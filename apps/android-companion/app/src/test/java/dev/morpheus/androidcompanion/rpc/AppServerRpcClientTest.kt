package dev.morpheus.androidcompanion.rpc

import kotlinx.coroutines.async
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonObject
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import okhttp3.WebSocketListener
import okio.ByteString
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit

class AppServerRpcClientTest {
    @Test
    fun requestCompletesWhenNotificationArrivesBeforeResponse() = runBlocking {
        val messages = LinkedBlockingQueue<String>()
        val server = MockWebServer()
        server.enqueue(
            MockResponse().withWebSocketUpgrade(
                object : WebSocketListener() {
                    override fun onMessage(webSocket: okhttp3.WebSocket, text: String) {
                        messages.add(text)
                        when {
                            text.contains("\"method\":\"initialize\"") -> {
                                webSocket.send("""{"id":"android-1","result":{"codexHome":"/tmp","userAgent":"test","platformFamily":"macos","platformOs":"macos"}}""")
                            }
                            text.contains("\"method\":\"thread/list\"") -> {
                                webSocket.send("""{"method":"thread/status/changed","params":{"threadId":"t1","lifecycleStatus":"active"}}""")
                                webSocket.send("""{"id":"android-2","result":{"data":[],"nextCursor":null,"backwardsCursor":null}}""")
                                webSocket.close(1000, "done")
                            }
                        }
                    }
                },
            ),
        )
        server.start()
        val client = AppServerRpcClient(server.url("/").toString().replace("http://", "ws://"), null)

        try {
            client.connect()
            val notification = async { client.serverNotifications.first() }
            val result = client.request("thread/list", JsonObject(emptyMap()))

            assertEquals("[]", result.jsonObject["data"].toString())
            assertEquals("thread/status/changed", notification.await().method)
            assertTrue(messages.poll(2, TimeUnit.SECONDS).orEmpty().contains("initialize"))
        } finally {
            client.close()
            server.shutdown()
        }
    }

    @Test
    fun serverInitiatedRequestDoesNotCollideWithPendingClientRequests() = runBlocking {
        val messages = LinkedBlockingQueue<String>()
        val server = MockWebServer()
        server.enqueue(
            MockResponse().withWebSocketUpgrade(
                object : WebSocketListener() {
                    override fun onMessage(webSocket: okhttp3.WebSocket, text: String) {
                        messages.add(text)
                        when {
                            text.contains("\"method\":\"initialize\"") -> {
                                webSocket.send("""{"id":"android-1","result":{}}""")
                            }
                            text.contains("\"method\":\"thread/list\"") -> {
                                // The app-server numbers its own requests from 0;
                                // id 1 used to collide with the client's pending[1].
                                webSocket.send(
                                    """{"id":1,"method":"item/commandExecution/requestApproval","params":{"threadId":"t1"}}""",
                                )
                                webSocket.send(
                                    """{"id":"android-2","result":{"data":[],"nextCursor":null}}""",
                                )
                                webSocket.close(1000, "done")
                            }
                        }
                    }

                    override fun onMessage(webSocket: okhttp3.WebSocket, bytes: ByteString) = Unit
                },
            ),
        )
        server.start()
        val client = AppServerRpcClient(server.url("/").toString().replace("http://", "ws://"), null)

        try {
            client.connect()
            val result = client.request("thread/list", JsonObject(emptyMap()))

            assertEquals("[]", result.jsonObject["data"].toString())
            val sent = generateSequence { messages.poll(500, TimeUnit.MILLISECONDS) }.toList()
            val initialize = sent.first { it.contains("\"method\":\"initialize\"") }
            val list = sent.first { it.contains("\"method\":\"thread/list\"") }
            assertTrue(initialize.contains("\"id\":\"android-1\""))
            assertTrue(list.contains("\"id\":\"android-2\""))
            val approvalReply = sent.firstOrNull {
                it.contains("\"id\":1") && it.contains("-32601")
            }
            assertTrue("server request must be answered with a JSON-RPC error: $sent", approvalReply != null)
        } finally {
            client.close()
            server.shutdown()
        }
    }

    @Test
    fun serverErrorCompletesMatchingRequestExceptionally() = runBlocking {
        val server = MockWebServer()
        server.enqueue(
            MockResponse().withWebSocketUpgrade(
                object : WebSocketListener() {
                    override fun onMessage(webSocket: okhttp3.WebSocket, text: String) {
                        when {
                            text.contains("\"method\":\"initialize\"") -> {
                                webSocket.send("""{"id":"android-1","result":{}}""")
                            }
                            text.contains("\"method\":\"thread/list\"") -> {
                                webSocket.send("""{"id":"android-2","error":{"code":-32603,"message":"boom"}}""")
                                webSocket.close(1000, "done")
                            }
                        }
                    }

                    override fun onMessage(webSocket: okhttp3.WebSocket, bytes: ByteString) = Unit
                },
            ),
        )
        server.start()
        val client = AppServerRpcClient(server.url("/").toString().replace("http://", "ws://"), null)
        try {
            client.connect()

            val error = runCatching { client.request("thread/list") }.exceptionOrNull()

            assertTrue(error is RpcError)
            assertEquals("boom", error?.message)
        } finally {
            client.close()
            server.shutdown()
        }
    }
}
