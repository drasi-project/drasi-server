#!/usr/bin/env python3

# Copyright 2025 The Drasi Authors.
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http:#www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.

"""
Simple Stock Price Generator for Testing
Sends price updates to Drasi HTTP Source using direct format
"""

import random
import os
import time
import requests
from datetime import datetime


TRADING_REACTION = 'sse-stream'


def wait_for_trading(server_url, instance_id):
    """HTTP snapshots have no replay cursor: wait until the app's queries run before live prices.

    The app merges its queries and the `sse-stream` reaction into the instance's
    definition; until the reaction exists the queries are not all there yet.
    Returns the `price-feed` source's component UUID.
    """
    url = f"{server_url}/api/v1/instances/{instance_id}/runtime"
    while True:
        try:
            response = requests.get(url, timeout=5)
            response.raise_for_status()
            body = response.json()
            data = body.get('data')
            if body.get('success') is not True or not isinstance(data, dict) \
                    or not isinstance(data.get('components'), list):
                raise ValueError('Invalid instance runtime response')
            components = {component['name']: component for component in data['components']}
            queries = [c for c in components.values() if c.get('role') == 'continuousModel' and c.get('continuousQuery') is True]
            failed = [c['name'] for c in queries if c.get('status') == 'Error']
            if failed:
                raise RuntimeError(f"Trading queries failed: {', '.join(failed)}")
            source = components.get('price-feed')
            if TRADING_REACTION in components and source and source.get('id') \
                    and queries and all(c.get('status') == 'Running' for c in queries):
                return source['id']
        except requests.RequestException as error:
            print(f"Waiting for Trading query initialization: {error}", flush=True)
        time.sleep(1)

def generate_price_update(symbol, base_price, volatility=0.02):
    """Generate a realistic price update"""
    change = random.gauss(0, volatility) * base_price
    new_price = max(base_price + change, 1.0)
    
    # Calculate previous close (simulated)
    previous_close = base_price * (1 + random.uniform(-0.05, 0.05))
    
    # Generate volume
    base_volume = random.randint(1000000, 50000000)
    volume = int(base_volume * (1 + random.uniform(-0.3, 0.3)))
    
    return {
        "symbol": symbol,
        "price": round(new_price, 2),
        "previous_close": round(previous_close, 2),
        "volume": volume,
        "timestamp": datetime.now().isoformat()
    }

def send_price_to_http_source(http_url, source_id, price_data):
    """Send price update to HTTP source using direct format"""
    
    # Create the direct format event
    event = {
        "operation": "update",
        "element": {
            "type": "node",
            "id": f"price_{price_data['symbol']}",
            "labels": ["stock_prices"],
            "properties": price_data
        },
        "timestamp": int(time.time() * 1_000_000_000)  # nanoseconds
    }
    
    url = f"{http_url}/sources/{source_id}/events"
    
    try:
        response = requests.post(url, json=event, timeout=10)
        if response.status_code == 200:
            print(f"✓ Sent price update for {price_data['symbol']}: ${price_data['price']}")
        else:
            print(f"✗ Failed to send {price_data['symbol']}: {response.status_code} - {response.text}")
    except requests.RequestException as e:
        print(f"✗ Error sending {price_data['symbol']}: {e}")

def main():
    # Configuration
    http_source_url = os.getenv('TRADING_PRICE_SOURCE_URL', 'http://localhost:9100')
    server_url = os.getenv('DRASI_SERVER_URL', 'http://localhost:8280')
    instance_id = os.getenv('DRASI_INSTANCE_ID', 'trading-server')
    
    # Stock symbols with base prices - all 50 stocks from the database
    stocks = {
        # Technology stocks
        "AAPL": 175.50,
        "MSFT": 405.25, 
        "GOOGL": 140.75,
        "META": 485.50,
        "NVDA": 880.25,
        "AMD": 165.30,
        "INTC": 42.80,
        "CRM": 285.40,
        "ORCL": 125.60,
        "ADBE": 520.30,
        
        # Financial stocks
        "JPM": 195.80,
        "BAC": 34.25,
        "WFC": 48.90,
        "GS": 425.60,
        "MS": 95.40,
        "V": 280.45,
        "MA": 465.20,
        "AXP": 185.30,
        "BLK": 785.60,
        "SCHW": 72.45,
        
        # Healthcare stocks
        "JNJ": 155.20,
        "UNH": 525.30,
        "PFE": 28.75,
        "ABBV": 175.40,
        "MRK": 125.80,
        "LLY": 785.60,
        "CVS": 72.45,
        "MDT": 82.30,
        "ABT": 115.40,
        "TMO": 545.20,
        
        # Consumer stocks
        "AMZN": 178.90,
        "TSLA": 250.30,
        "WMT": 165.40,
        "HD": 385.60,
        "DIS": 92.15,
        "NKE": 98.40,
        "MCD": 285.30,
        "SBUX": 92.45,
        "PG": 165.80,
        "KO": 62.30,
        
        # Energy stocks
        "XOM": 105.80,
        "CVX": 145.60,
        "COP": 115.40,
        "SLB": 52.30,
        "EOG": 125.60,
        
        # Industrial stocks
        "BA": 215.70,
        "CAT": 285.30,
        "GE": 165.40,
        "UPS": 145.60,
        "HON": 205.30
    }
    
    print(f"Starting simple price generator...")
    print(f"HTTP Source URL: {http_source_url}")
    print(f"Generating prices for {len(stocks)} stocks")
    print("-" * 50)
    
    print("Waiting for the app to add and start its queries...", flush=True)
    # The HTTP source's event route takes the source's component UUID, not its name.
    source_id = wait_for_trading(server_url, instance_id)
    print(f"Source ID: {source_id}")
    # Send initial prices for all stocks
    print("Sending initial prices...")
    for symbol, base_price in stocks.items():
        price_data = generate_price_update(symbol, base_price)
        send_price_to_http_source(http_source_url, source_id, price_data)
        time.sleep(0.1)  # Small delay between initial updates
    
    print("-" * 50)
    print("Starting continuous price updates (Ctrl+C to stop)...")
    
    try:
        while True:
            source_id = wait_for_trading(server_url, instance_id)
            # Pick a random subset of stocks to update
            num_updates = random.randint(3, 8)
            symbols_to_update = random.sample(list(stocks.keys()), num_updates)
            
            for symbol in symbols_to_update:
                # Update the base price slightly for next iteration
                current_price = stocks[symbol]
                stocks[symbol] = current_price * (1 + random.uniform(-0.001, 0.001))
                
                # Generate and send update
                price_data = generate_price_update(symbol, stocks[symbol])
                send_price_to_http_source(http_source_url, source_id, price_data)
            
            # Wait before next batch
            time.sleep(random.uniform(1, 3))
            
    except KeyboardInterrupt:
        print("\n" + "-" * 50)
        print("Price generator stopped")

if __name__ == "__main__":
    main()