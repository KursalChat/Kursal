package com.nonpolynomial.btleplug.android.impl;

import android.annotation.SuppressLint;
import android.bluetooth.BluetoothAdapter;
import android.bluetooth.BluetoothDevice;
import android.bluetooth.BluetoothGatt;
import android.bluetooth.BluetoothGattCallback;
import android.bluetooth.BluetoothGattCharacteristic;
import android.bluetooth.BluetoothGattDescriptor;
import android.bluetooth.BluetoothGattService;
import android.os.SystemClock;
import android.util.Log;

import java.lang.ref.WeakReference;
import java.util.ArrayList;
import java.util.LinkedList;
import java.util.List;
import java.util.Queue;
import java.util.UUID;
import java.util.concurrent.Executors;
import java.util.concurrent.ScheduledExecutorService;
import java.util.concurrent.TimeUnit;

import io.github.gedgygedgy.rust.future.Future;
import io.github.gedgygedgy.rust.stream.QueueStream;
import io.github.gedgygedgy.rust.future.SimpleFuture;
import io.github.gedgygedgy.rust.stream.Stream;

@SuppressWarnings("unused") // Native code uses this class.
class Peripheral {
    private static final String TAG = "Peripheral";
    private static final UUID CLIENT_CHARACTERISTIC_CONFIGURATION_DESCRIPTOR = new UUID(0x00002902_0000_1000L, 0x8000_00805f9b34fbL);

    static final int GATT_ERROR = 133;
    static final int HCI_ERR_CONNECTION_FAILED_ESTABLISHMENT = 0x3e;
    static final int MAX_CONNECT_RETRIES = 2;
    static final long CONNECT_RETRY_DELAY_MS = 200;
    static final long CONNECT_RETRY_MAX_ELAPSED_MS = 10_000;

    private static final ScheduledExecutorService RETRY_EXECUTOR =
            Executors.newSingleThreadScheduledExecutor(r -> {
                Thread t = new Thread(r, "btleplug-connect-retry");
                t.setDaemon(true);
                return t;
            });

    private final BluetoothDevice device;
    private final Adapter adapter;
    private BluetoothGatt gatt;
    private final Callback callback;
    private boolean connected = false;
    private boolean suppressDisconnectNotification = false;

    // Cached connection parameters from onConnectionUpdated callback
    private int connectionInterval = -1;  // in 1.25ms units
    private int connectionLatency = -1;
    private int supervisionTimeout = -1;  // in 10ms units

    private final Queue<Runnable> commandQueue = new LinkedList<>();
    private final LinkedList<WeakReference<QueueStream<BluetoothGattCharacteristic>>> notificationStreams = new LinkedList<>();
    private boolean executingCommand = false;
    private CommandCallback commandCallback;

    public Peripheral(Adapter adapter, String address) {
        BluetoothAdapter bluetoothAdapter = BluetoothAdapter.getDefaultAdapter();
        if (bluetoothAdapter == null) {
            throw new NoBluetoothAdapterException();
        }
        this.device = bluetoothAdapter.getRemoteDevice(address);
        this.adapter = adapter;
        this.callback = new Callback();
    }

    @SuppressLint("MissingPermission")
    public Future<Void> connect() {
        SimpleFuture<Void> future = new SimpleFuture<>();
        synchronized (this) {
            this.queueCommand(() -> this.attemptConnect(future, 0));
        }
        return future;
    }

    static boolean shouldRetryConnect(int status, int attempt, long attemptElapsedMs) {
        if (attempt >= MAX_CONNECT_RETRIES) {
            return false;
        }
        if (status != GATT_ERROR && status != HCI_ERR_CONNECTION_FAILED_ESTABLISHMENT) {
            return false;
        }
        return attemptElapsedMs < CONNECT_RETRY_MAX_ELAPSED_MS;
    }

    @SuppressLint("MissingPermission")
    private void attemptConnect(SimpleFuture<Void> future, int attempt) {
        this.asyncWithFuture(future, () -> {
            long attemptStartMs = SystemClock.elapsedRealtime();
            CommandCallback callback = new CommandCallback(future) {
                @Override
                public void onConnectionStateChange(BluetoothGatt gatt, int status, int newState) {
                    Peripheral.this.asyncWithFuture(future, () -> {
                        if (status != BluetoothGatt.GATT_SUCCESS) {
                            long attemptElapsedMs = SystemClock.elapsedRealtime() - attemptStartMs;
                            if (newState == BluetoothGatt.STATE_DISCONNECTED
                                    && Peripheral.shouldRetryConnect(status, attempt, attemptElapsedMs)) {
                                if (Peripheral.this.gatt != null) {
                                    Peripheral.this.gatt.close();
                                    Peripheral.this.gatt = null;
                                }
                                Peripheral.this.commandCallback = null;
                                Peripheral.this.suppressDisconnectNotification = true;
                                RETRY_EXECUTOR.schedule(() -> {
                                    Peripheral.this.dispatchToCommandCallback("connectRetry", () -> {
                                        synchronized (Peripheral.this) {
                                            Peripheral.this.attemptConnect(future, attempt + 1);
                                        }
                                    });
                                }, CONNECT_RETRY_DELAY_MS, TimeUnit.MILLISECONDS);
                                return;
                            }

                            if (Peripheral.this.gatt != null) {
                                Peripheral.this.gatt.close();
                                Peripheral.this.gatt = null;
                            }
                            Peripheral.this.connected = false;
                            throw new NotConnectedException();
                        }

                        if (newState == BluetoothGatt.STATE_CONNECTED) {
                            Peripheral.this.wakeCommand(future, null);
                        }
                    });
                }
            };

            if (this.connected) {
                Peripheral.this.wakeCommand(future, null);
            } else if (this.gatt == null) {
                try {
                    this.setCommandCallback(callback);
                    this.gatt = this.device.connectGatt(null, false, this.callback);
                    if (this.gatt == null) {
                        throw new NotConnectedException();
                    }
                } catch (SecurityException ex) {
                    throw new PermissionDeniedException(ex);
                }
            } else {
                this.setCommandCallback(callback);
                if (!this.gatt.connect()) {
                    throw new RuntimeException("Unable to reconnect to device");
                }
            }
        });
    }

    @SuppressLint("MissingPermission")
    public Future<Void> disconnect() {
        SimpleFuture<Void> future = new SimpleFuture<>();
        synchronized (this) {
            this.queueCommand(() -> {
                this.asyncWithFuture(future, () -> {
                    if (!this.connected) {
                        Peripheral.this.wakeCommand(future, null);
                    } else {
                        this.setCommandCallback(new CommandCallback(future) {
                            @Override
                            public void onConnectionStateChange(BluetoothGatt gatt, int status, int newState) {
                                Peripheral.this.asyncWithFuture(future, () -> {
                                    if (status != BluetoothGatt.GATT_SUCCESS) {
                                        throw new RuntimeException("Unable to disconnect, status: " + status);
                                    }

                                    if (newState == BluetoothGatt.STATE_DISCONNECTED) {
                                        Peripheral.this.gatt.close();
                                        Peripheral.this.gatt = null;
                                        Peripheral.this.wakeCommand(future, null);
                                    }
                                });
                            }
                        });
                        this.gatt.disconnect();
                    }
                });
            });
        }
        return future;
    }

    public boolean isConnected() {
        return this.connected;
    }

    @SuppressLint("MissingPermission")
    public String getDeviceName() {
        return this.device.getName();
    }

    /**
     * Returns cached connection parameters as [interval, latency, timeout],
     * or null if not yet available. Interval is in 1.25ms units, timeout in 10ms units.
     */
    public synchronized int[] getConnectionParameters() {
        if (this.connectionInterval < 0) {
            return null;
        }
        return new int[] { this.connectionInterval, this.connectionLatency, this.supervisionTimeout };
    }

    /**
     * Request a connection priority change.
     * @param priority 0=BALANCED, 1=HIGH, 2=LOW_POWER
     */
    @SuppressLint("MissingPermission")
    public synchronized boolean requestConnectionPriority(int priority) {
        if (!this.connected || this.gatt == null) {
            throw new NotConnectedException();
        }
        return this.gatt.requestConnectionPriority(priority);
    }

    @SuppressLint("MissingPermission")
    public Future<Integer> requestMtu(int mtu) {
        SimpleFuture<Integer> future = new SimpleFuture<>();
        synchronized (this) {
            this.queueCommand(() -> {
                this.asyncWithFuture(future, () -> {
                    if (!this.connected) {
                        throw new NotConnectedException();
                    }
                    this.setCommandCallback(new CommandCallback(future) {
                        @Override
                        public void onMtuChanged(BluetoothGatt gatt, int mtu, int status) {
                            Peripheral.this.asyncWithFuture(future, () -> {
                                if (status != BluetoothGatt.GATT_SUCCESS) {
                                    throw new RuntimeException("MTU negotiation failed, status: " + status);
                                }
                                Peripheral.this.wakeCommand(future, mtu);
                            });
                        }
                    });
                    if (!this.gatt.requestMtu(mtu)) {
                        throw new RuntimeException("Unable to request MTU");
                    }
                });
            });
        }
        return future;
    }

    @SuppressLint("MissingPermission")
    public Future<byte[]> read(UUID uuid) {
        SimpleFuture<byte[]> future = new SimpleFuture<>();
        synchronized (this) {
            this.queueCommand(() -> {
                this.asyncWithFuture(future, () -> {
                    if (!this.connected) {
                        throw new NotConnectedException();
                    }

                    BluetoothGattCharacteristic characteristic = this.getCharacteristicByUuid(uuid);
                    this.setCommandCallback(new CommandCallback(future) {
                        @Override
                        public void onCharacteristicRead(BluetoothGatt gatt, BluetoothGattCharacteristic characteristic, int status) {
                            Peripheral.this.asyncWithFuture(future, () -> {
                                if (status != BluetoothGatt.GATT_SUCCESS) {
                                    throw new RuntimeException("Unable to read characteristic, status: " + status);
                                }

                                if (!characteristic.getUuid().equals(uuid)) {
                                    throw new UnexpectedCharacteristicException();
                                }

                                Peripheral.this.wakeCommand(future, characteristic.getValue());
                            });
                        }
                    });
                    if (!this.gatt.readCharacteristic(characteristic)) {
                        throw new RuntimeException("Unable to read characteristic");
                    }
                });
            });
        }
        return future;
    }

    @SuppressLint("MissingPermission")
    public Future<Void> write(UUID uuid, byte[] data, int writeType) {
        SimpleFuture<Void> future = new SimpleFuture<>();
        synchronized (this) {
            this.queueCommand(() -> {
                this.asyncWithFuture(future, () -> {
                    if (!this.connected) {
                        throw new NotConnectedException();
                    }

                    BluetoothGattCharacteristic characteristic = this.getCharacteristicByUuid(uuid);
                    characteristic.setValue(data);
                    characteristic.setWriteType(writeType);
                    this.setCommandCallback(new CommandCallback(future) {
                        @Override
                        public void onCharacteristicWrite(BluetoothGatt gatt, BluetoothGattCharacteristic characteristic, int status) {
                            Peripheral.this.asyncWithFuture(future, () -> {
                                if (status != BluetoothGatt.GATT_SUCCESS) {
                                    throw new RuntimeException("Unable to write characteristic, status: " + status);
                                }

                                if (!characteristic.getUuid().equals(uuid)) {
                                    throw new UnexpectedCharacteristicException();
                                }

                                Peripheral.this.wakeCommand(future, null);
                            });
                        }
                    });
                    if (!this.gatt.writeCharacteristic(characteristic)) {
                        throw new RuntimeException("Unable to write characteristic");
                    }
                });
            });
        }
        return future;
    }

    @SuppressLint("MissingPermission")
    public Future<List<BluetoothGattService>> discoverServices() {
        SimpleFuture<List<BluetoothGattService>> future = new SimpleFuture<>();
        synchronized (this) {
            this.queueCommand(() -> {
                this.asyncWithFuture(future, () -> {
                    if (!this.connected) {
                        throw new NotConnectedException();
                    }

                    this.setCommandCallback(new CommandCallback(future) {
                        @Override
                        public void onServicesDiscovered(BluetoothGatt gatt, int status) {
                            Peripheral.this.asyncWithFuture(future, () -> {
                                if (status != BluetoothGatt.GATT_SUCCESS) {
                                    throw new RuntimeException("Unable to discover services, status: " + status);
                                }

                                Peripheral.this.wakeCommand(future, gatt.getServices());
                            });
                        }
                    });
                    if (!this.gatt.discoverServices()) {
                        throw new RuntimeException("Unable to discover services");
                    }
                });
            });
        }
        return future;
    }

    @SuppressLint("MissingPermission")
    public Future<Void> setCharacteristicNotification(UUID uuid, boolean enable) {
        SimpleFuture<Void> future = new SimpleFuture<>();
        synchronized (this) {
            this.queueCommand(() -> {
                this.asyncWithFuture(future, () -> {
                    if (!this.connected) {
                        throw new NotConnectedException();
                    }

                    BluetoothGattCharacteristic characteristic = this.getCharacteristicByUuid(uuid);
                    if (!this.gatt.setCharacteristicNotification(characteristic, enable)) {
                        throw new RuntimeException("Unable to set characteristic notification");
                    }

                    BluetoothGattDescriptor descriptor = characteristic.getDescriptor(CLIENT_CHARACTERISTIC_CONFIGURATION_DESCRIPTOR);
                    byte[] cccdValue;
                    if (!enable) {
                        cccdValue = BluetoothGattDescriptor.DISABLE_NOTIFICATION_VALUE;
                    } else if ((characteristic.getProperties() & BluetoothGattCharacteristic.PROPERTY_INDICATE) != 0) {
                        cccdValue = BluetoothGattDescriptor.ENABLE_INDICATION_VALUE;
                    } else {
                        cccdValue = BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE;
                    }
                    descriptor.setValue(cccdValue);
                    if (!this.gatt.writeDescriptor(descriptor)) {
                        throw new RuntimeException("Unable to write client characteristic configuration descriptor");
                    }

                    this.setCommandCallback(new CommandCallback(future) {
                        @Override
                        public void onDescriptorWrite(BluetoothGatt gatt, BluetoothGattDescriptor descriptor, int status) {
                            Peripheral.this.asyncWithFuture(future, () -> {
                                if (status != BluetoothGatt.GATT_SUCCESS) {
                                    throw new RuntimeException("Unable to write client characteristic configuration descriptor, status: " + status);
                                }

                                if (!descriptor.getUuid().equals(CLIENT_CHARACTERISTIC_CONFIGURATION_DESCRIPTOR) || !descriptor.getCharacteristic().getUuid().equals(uuid)) {
                                    throw new UnexpectedCharacteristicException();
                                }

                                Peripheral.this.wakeCommand(future, null);
                            });
                        }
                    });
                });
            });
        }
        return future;
    }

    public Stream<BluetoothGattCharacteristic> getNotifications() {
        QueueStream<BluetoothGattCharacteristic> stream = new QueueStream<>();
        synchronized (this) {
            this.notificationStreams.add(new WeakReference<>(stream));
        }
        return stream;
    }

    @SuppressLint("MissingPermission")
    public Future<byte[]> readDescriptor(UUID characteristic, UUID uuid) {
        SimpleFuture<byte[]> future = new SimpleFuture<>();
        synchronized (this) {
            this.queueCommand(() -> {
                this.asyncWithFuture(future, () -> {
                    if (!this.connected) {
                        throw new NotConnectedException();
                    }

                    BluetoothGattDescriptor descriptor = this.getDescriptorByUuid(characteristic, uuid);
                    this.setCommandCallback(new CommandCallback(future) {
                        @Override
                        public void onDescriptorRead(BluetoothGatt gatt, BluetoothGattDescriptor descriptor, int status) {
                            Peripheral.this.asyncWithFuture(future, () -> {
                                if (status != BluetoothGatt.GATT_SUCCESS) {
                                    throw new RuntimeException("Unable to read descriptor, status: " + status);
                                }

                                if (!descriptor.getUuid().equals(uuid)) {
                                    throw new UnexpectedCharacteristicException();
                                }

                                Peripheral.this.wakeCommand(future, descriptor.getValue());
                            });
                        }
                    });
                    if (!this.gatt.readDescriptor(descriptor)) {
                        throw new RuntimeException("Unable to read descriptor");
                    }
                });
            });
        }
        return future;
    }

    @SuppressLint("MissingPermission")
    public Future<Void> writeDescriptor(UUID characteristic, UUID uuid, byte[] data) {
        SimpleFuture<Void> future = new SimpleFuture<>();
        synchronized (this) {
            this.queueCommand(() -> {
                this.asyncWithFuture(future, () -> {
                    if (!this.connected) {
                        throw new NotConnectedException();
                    }

                    BluetoothGattDescriptor descriptor = this.getDescriptorByUuid(characteristic, uuid);
                    descriptor.setValue(data);
                    this.setCommandCallback(new CommandCallback(future) {
                        @Override
                        public void onDescriptorWrite(BluetoothGatt gatt, BluetoothGattDescriptor descriptor, int status) {
                            Peripheral.this.asyncWithFuture(future, () -> {
                                if (status != BluetoothGatt.GATT_SUCCESS) {
                                    throw new RuntimeException("Unable to write descriptor, status: " + status);
                                }

                                if (!descriptor.getUuid().equals(uuid)) {
                                    throw new UnexpectedCharacteristicException();
                                }

                                Peripheral.this.wakeCommand(future, null);
                            });
                        }
                    });
                    if (!this.gatt.writeDescriptor(descriptor)) {
                        throw new RuntimeException("Unable to write descriptor");
                    }
                });
            });
        }
        return future;
    }

    @SuppressLint("MissingPermission")
    public Future<Integer> readRemoteRssi() {
        SimpleFuture<Integer> future = new SimpleFuture<>();
        synchronized (this) {
            this.queueCommand(() -> {
                this.asyncWithFuture(future, () -> {
                    if (!this.connected) {
                        throw new NotConnectedException();
                    }
                    this.setCommandCallback(new CommandCallback(future) {
                        @Override
                        public void onReadRemoteRssi(BluetoothGatt gatt, int rssi, int status) {
                            Peripheral.this.asyncWithFuture(future, () -> {
                                if (status != BluetoothGatt.GATT_SUCCESS) {
                                    throw new RuntimeException("RSSI read failed, status: " + status);
                                }
                                Peripheral.this.wakeCommand(future, rssi);
                            });
                        }
                    });
                    if (!this.gatt.readRemoteRssi()) {
                        throw new RuntimeException("Unable to read remote RSSI");
                    }
                });
            });
        }
        return future;
    }

    @SuppressLint("MissingPermission")
    private List<BluetoothGattCharacteristic> getCharacteristics() {
        List<BluetoothGattCharacteristic> result = new ArrayList<>();
        if (this.gatt != null) {
            for (BluetoothGattService service : this.gatt.getServices()) {
                result.addAll(service.getCharacteristics());
            }
        }
        return result;
    }

    @SuppressLint("MissingPermission")
    private BluetoothGattCharacteristic getCharacteristicByUuid(UUID uuid) {
        for (BluetoothGattCharacteristic characteristic : this.getCharacteristics()) {
            if (characteristic.getUuid().equals(uuid)) {
                return characteristic;
            }
        }

        throw new NoSuchCharacteristicException();
    }

    @SuppressLint("MissingPermission")
    private BluetoothGattDescriptor getDescriptorByUuid(UUID characteristicUuid, UUID uuid) {
        BluetoothGattCharacteristic characteristic = getCharacteristicByUuid(characteristicUuid);
        for (BluetoothGattDescriptor descriptor : characteristic.getDescriptors()) {
            if (descriptor.getUuid().equals(uuid)) {
                return descriptor;
            }
        }

        throw new NoSuchCharacteristicException();
    }

    private void queueCommand(Runnable callback) {
        if (this.executingCommand) {
            this.commandQueue.add(callback);
        } else {
            this.executingCommand = true;
            callback.run();
        }
    }

    private void setCommandCallback(CommandCallback callback) {
        assert this.commandCallback == null;
        this.commandCallback = callback;
    }

    private void runNextCommand() {
        assert this.executingCommand;
        this.commandCallback = null;
        if (this.commandQueue.isEmpty()) {
            this.executingCommand = false;
        } else {
            Runnable callback = this.commandQueue.remove();
            callback.run();
        }
    }

    private <T> void wakeCommand(SimpleFuture<T> future, T result) {
        future.wake(result);
        this.runNextCommand();
    }

    private <T> void asyncWithFuture(SimpleFuture<T> future, Runnable callback) {
        try {
            callback.run();
        } catch (Throwable ex) {
            future.wakeWithThrowable(ex);
            this.runNextCommand();
        }
    }

    private void dispatchToCommandCallback(String callbackName, Runnable dispatch) {
        try {
            dispatch.run();
        } catch (Throwable ex) {
            Log.e(TAG, "Unexpected exception dispatching " + callbackName, ex);
        }
    }

    private class Callback extends BluetoothGattCallback {
        @Override
        public void onConnectionStateChange(BluetoothGatt gatt, int status, int newState) {
            boolean suppressDisconnectNotification;
            boolean nowConnected;
            synchronized (Peripheral.this) {
                if (gatt != Peripheral.this.gatt) {
                    Log.w(TAG, "Ignoring onConnectionStateChange for stale gatt");
                    return;
                }
                switch (newState) {
                    case BluetoothGatt.STATE_CONNECTED:
                        Peripheral.this.connected = true;
                        break;
                    case BluetoothGatt.STATE_DISCONNECTED:
                        Peripheral.this.connected = false;
                        break;
                }
                Peripheral.this.suppressDisconnectNotification = false;
                if (Peripheral.this.commandCallback != null) {
                    Peripheral.this.dispatchToCommandCallback("onConnectionStateChange",
                            () -> Peripheral.this.commandCallback.onConnectionStateChange(gatt, status, newState));
                }
                if (newState == BluetoothGatt.STATE_DISCONNECTED && Peripheral.this.gatt == gatt) {
                    gatt.close();
                    Peripheral.this.gatt = null;
                }
                suppressDisconnectNotification = Peripheral.this.suppressDisconnectNotification;
                nowConnected = Peripheral.this.connected;
            }
            switch (newState) {
                case BluetoothGatt.STATE_CONNECTED:
                    if (nowConnected) {
                        Peripheral.this.adapter.onConnectionStateChanged(Peripheral.this.device.getAddress(), true);
                    }
                    break;
                case BluetoothGatt.STATE_DISCONNECTED:
                    if (!suppressDisconnectNotification) {
                        Peripheral.this.adapter.onConnectionStateChanged(Peripheral.this.device.getAddress(), false);
                    }
                    break;
            }
        }

        @Override
        public void onCharacteristicRead(BluetoothGatt gatt, BluetoothGattCharacteristic characteristic, int status) {
            synchronized (Peripheral.this) {
                if (Peripheral.this.commandCallback != null) {
                    Peripheral.this.dispatchToCommandCallback("onCharacteristicRead",
                            () -> Peripheral.this.commandCallback.onCharacteristicRead(gatt, characteristic, status));
                }
            }
        }

        @Override
        public void onCharacteristicWrite(BluetoothGatt gatt, BluetoothGattCharacteristic characteristic, int status) {
            synchronized (Peripheral.this) {
                if (Peripheral.this.commandCallback != null) {
                    Peripheral.this.dispatchToCommandCallback("onCharacteristicWrite",
                            () -> Peripheral.this.commandCallback.onCharacteristicWrite(gatt, characteristic, status));
                }
            }
        }

        @Override
        public void onServicesDiscovered(BluetoothGatt gatt, int status) {
            synchronized (Peripheral.this) {
                if (Peripheral.this.commandCallback != null) {
                    Peripheral.this.dispatchToCommandCallback("onServicesDiscovered",
                            () -> Peripheral.this.commandCallback.onServicesDiscovered(gatt, status));
                }
            }
        }

        @Override
        public void onCharacteristicChanged(BluetoothGatt gatt, BluetoothGattCharacteristic characteristic) {
            BluetoothGattCharacteristic characteristic2 = new BluetoothGattCharacteristic(characteristic.getUuid(), characteristic.getProperties(), characteristic.getPermissions());
            characteristic2.setValue(characteristic.getValue());
            synchronized (Peripheral.this) {
                for (WeakReference<QueueStream<BluetoothGattCharacteristic>> ref : Peripheral.this.notificationStreams) {
                    QueueStream<BluetoothGattCharacteristic> stream = ref.get();
                    if (stream != null) {
                        stream.add(characteristic2);
                    }
                }
            }
        }

        @Override
        public void onDescriptorRead(BluetoothGatt gatt, BluetoothGattDescriptor descriptor, int status) {
            synchronized (Peripheral.this) {
                if (Peripheral.this.commandCallback != null) {
                    Peripheral.this.dispatchToCommandCallback("onDescriptorRead",
                            () -> Peripheral.this.commandCallback.onDescriptorRead(gatt, descriptor, status));
                }
            }
        }

        @Override
        public void onDescriptorWrite(BluetoothGatt gatt, BluetoothGattDescriptor descriptor, int status) {
            synchronized (Peripheral.this) {
                if (Peripheral.this.commandCallback != null) {
                    Peripheral.this.dispatchToCommandCallback("onDescriptorWrite",
                            () -> Peripheral.this.commandCallback.onDescriptorWrite(gatt, descriptor, status));
                }
            }
        }

        @Override
        public void onMtuChanged(BluetoothGatt gatt, int mtu, int status) {
            synchronized (Peripheral.this) {
                if (Peripheral.this.commandCallback != null) {
                    Peripheral.this.dispatchToCommandCallback("onMtuChanged",
                            () -> Peripheral.this.commandCallback.onMtuChanged(gatt, mtu, status));
                }
            }
        }

        @Override
        public void onReadRemoteRssi(BluetoothGatt gatt, int rssi, int status) {
            synchronized (Peripheral.this) {
                if (Peripheral.this.commandCallback != null) {
                    Peripheral.this.dispatchToCommandCallback("onReadRemoteRssi",
                            () -> Peripheral.this.commandCallback.onReadRemoteRssi(gatt, rssi, status));
                }
            }
        }

        // Note: onConnectionUpdated is a hidden API in BluetoothGattCallback — no @Override.
        public void onConnectionUpdated(BluetoothGatt gatt, int interval, int latency, int timeout, int status) {
            if (status == BluetoothGatt.GATT_SUCCESS) {
                synchronized (Peripheral.this) {
                    Peripheral.this.connectionInterval = interval;
                    Peripheral.this.connectionLatency = latency;
                    Peripheral.this.supervisionTimeout = timeout;
                }
            }
        }
    }

    private abstract class CommandCallback extends BluetoothGattCallback {
        private final SimpleFuture<?> future;

        CommandCallback(SimpleFuture<?> future) {
            this.future = future;
        }

        @Override
        public void onConnectionStateChange(BluetoothGatt gatt, int status, int newState) {
            if (newState == BluetoothGatt.STATE_DISCONNECTED) {
                Peripheral.this.asyncWithFuture(this.future, () -> {
                    if (Peripheral.this.gatt != null) {
                        Peripheral.this.gatt.close();
                        Peripheral.this.gatt = null;
                    }
                    throw new NotConnectedException();
                });
            }
        }

        @Override
        public void onCharacteristicRead(BluetoothGatt gatt, BluetoothGattCharacteristic characteristic, int status) {
            Log.w(TAG, "Unexpected onCharacteristicRead callback");
        }

        @Override
        public void onCharacteristicWrite(BluetoothGatt gatt, BluetoothGattCharacteristic characteristic, int status) {
            Log.w(TAG, "Unexpected onCharacteristicWrite callback");
        }

        @Override
        public void onDescriptorRead(BluetoothGatt gatt, BluetoothGattDescriptor descriptor,
                                     int status) {
            Log.w(TAG, "Unexpected onDescriptorRead callback");
        }

        @Override
        public void onServicesDiscovered(BluetoothGatt gatt, int status) {
            Log.w(TAG, "Unexpected onServicesDiscovered callback");
        }

        @Override
        public void onDescriptorWrite(BluetoothGatt gatt, BluetoothGattDescriptor descriptor, int status) {
            Log.w(TAG, "Unexpected onDescriptorWrite callback");
        }

        @Override
        public void onMtuChanged(BluetoothGatt gatt, int mtu, int status) {
            Log.w(TAG, "Unexpected onMtuChanged callback");
        }

        @Override
        public void onReadRemoteRssi(BluetoothGatt gatt, int rssi, int status) {
            Log.w(TAG, "Unexpected onReadRemoteRssi callback");
        }
    }
}
