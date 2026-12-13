// SPDX-License-Identifier: GPL-3.0-or-later
// A small digital design for the VCD and FST reader tests: a 4-bit counter with a reset, an
// 8-bit bus that is undriven (z) while its output enable is low and unknown (x) before reset,
// and a real-valued ramp. The counter's clock is the testbench clock, so the two names share
// one signal in the files (an alias).
`timescale 1ns / 1ps

module counter (
    input  wire       clk,
    input  wire       rst,
    input  wire       oe,
    output reg  [3:0] count,
    output wire [7:0] bus
);
    reg [7:0] data;
    always @(posedge clk) begin
        if (rst) begin
            count <= 4'd0;
            data  <= 8'h00;
        end else begin
            count <= count + 4'd1;
            data  <= data + 8'h11;
        end
    end
    assign bus = oe ? data : 8'bz;
endmodule

module tb;
    reg        clk = 1'b0;
    reg        rst = 1'b1;
    reg        oe  = 1'b0;
    real       ramp = 0.0;
    wire [3:0] count;
    wire [7:0] bus;

    counter dut (.clk(clk), .rst(rst), .oe(oe), .count(count), .bus(bus));

    always #5 clk = ~clk;
    always #10 ramp = ramp + 0.25;

    initial begin
        $dumpfile(`DUMPFILE);
        $dumpvars(0, tb);
        #12 rst = 1'b0;
        #20 oe = 1'b1;
        #100 oe = 1'b0;
        #30 $finish;
    end
endmodule
